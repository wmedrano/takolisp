use std::collections::HashSet;

use crate::{
    Handle, Heap, Module, ModuleSource, SlabOverflow,
    ast::{Ast, AstKind},
    error::OptionExt,
    upvalue::UpvalueSource,
    val::{
        Symbol, Val,
        function::{BytecodeFunction, BytecodeFunctionBuilder, Instruction},
    },
};

/// A variable captured from an enclosing lexical scope by a lambda.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Capture {
    name: Symbol,
    source: UpvalueSource,
}

#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CompilerError {
    ModuleNotFound(ModuleSource),
    ImportNotFound {
        module: ModuleSource,
        alias: Symbol,
    },
    DefineNotAtTopLevel,
    ImportNotAtTopLevel,
    ImportAliasConflict {
        alias: Symbol,
        existing: ModuleSource,
        new: ModuleSource,
    },
    HeapOverflow,
    #[allow(dead_code)]
    NotImplemented(&'static str),
}

impl From<SlabOverflow> for CompilerError {
    fn from(_: SlabOverflow) -> Self {
        CompilerError::HeapOverflow
    }
}

struct FunctionScope {
    parameters: Vec<Symbol>,
    active_locals: Vec<(Symbol, usize)>,
    locals_count: usize,
    captures: Vec<Capture>,
    instructions: Vec<Instruction>,
}

impl FunctionScope {
    fn new(parameters: Vec<Symbol>) -> Self {
        Self {
            parameters,
            active_locals: Vec::new(),
            locals_count: 0,
            captures: Vec::new(),
            instructions: Vec::new(),
        }
    }

    fn add_capture(&mut self, name: Symbol, source: UpvalueSource) -> usize {
        if let Some(idx) = self
            .captures
            .iter()
            .position(|capture| capture.source == source)
        {
            return idx;
        }
        let idx = self.captures.len();
        self.captures.push(Capture { name, source });
        idx
    }

    fn push_local(&mut self, name: Symbol) -> usize {
        let idx = self.locals_count + self.parameters.len();
        self.active_locals.push((name, idx));
        self.locals_count += 1;
        idx
    }

    fn pop_locals(&mut self, count: usize) {
        for _ in 0..count {
            self.active_locals.pop();
        }
    }

    fn find_local(&self, name: Symbol) -> Option<usize> {
        if let Some((_, local_idx)) = self
            .active_locals
            .iter()
            .rfind(|(local_name, _)| *local_name == name)
        {
            return Some(*local_idx);
        }
        if let Some(local_idx) = self.parameters.iter().rposition(|param| *param == name) {
            return Some(local_idx);
        }
        None
    }

    fn into_bytecode(
        self,
        module_handle: Handle<Module>,
        name: Option<Symbol>,
    ) -> BytecodeFunction {
        let captures = self
            .captures
            .into_iter()
            .map(|capture| capture.source)
            .collect();
        BytecodeFunctionBuilder {
            module_handle,
            name,
            parameters: self.parameters,
            locals_count: self.locals_count,
            instructions: self.instructions,
            captures,
        }
        .build()
    }
}

pub(crate) struct Compiler<'a> {
    module_source: ModuleSource,
    module_handle: Handle<Module>,
    heap: &'a mut Heap,
    scopes: Vec<FunctionScope>,
    declared_symbols: HashSet<Symbol>,
}

impl<'a> Compiler<'a> {
    pub(crate) fn new(
        module_source: ModuleSource,
        heap: &'a mut Heap,
        parameters: Vec<Symbol>,
    ) -> Compiler<'a> {
        let (module_handle, _) = heap.modules.get_or_create(&module_source);
        Compiler {
            module_source,
            module_handle,
            heap,
            scopes: vec![FunctionScope::new(parameters)],
            declared_symbols: HashSet::new(),
        }
    }

    pub(crate) fn for_module(module: ModuleSource, heap: &'a mut Heap) -> Compiler<'a> {
        Self::new(module, heap, Vec::new())
    }

    fn current_scope(&self) -> &FunctionScope {
        self.scopes
            .last()
            .expect("compiler always has at least one scope")
    }

    fn current_scope_mut(&mut self) -> &mut FunctionScope {
        self.scopes
            .last_mut()
            .expect("compiler always has at least one scope")
    }

    fn into_bytecode(mut self) -> BytecodeFunction {
        self.scopes
            .pop()
            .expect("compiler always has at least one scope")
            .into_bytecode(self.module_handle, None)
    }

    fn compile_root(&mut self, ast: &Ast, tail_call: bool) -> Result<(), CompilerError> {
        self.prepare_module(ast, true)?;
        self.compile_one(ast, tail_call)?;
        Ok(())
    }

    pub(crate) fn compile(mut self, ast: &Ast) -> Result<BytecodeFunction, CompilerError> {
        self.compile_root(ast, true)?;
        Ok(self.into_bytecode())
    }

    pub(crate) fn compile_module(mut self, ast: &Ast) -> Result<BytecodeFunction, CompilerError> {
        match &self.module_source {
            ModuleSource::File(_) => {
                self.compile_root(ast, false)?;
                self.push(Instruction::MarkLoaded(self.module_handle));
                self.push(Instruction::Return);
                Ok(self.into_bytecode())
            }
            ModuleSource::Internal(_) => self.compile(ast),
        }
    }

    // Create `self.module` if needed and validate that that the expression occurs in the right
    // place.
    fn prepare_module(&mut self, ast: &Ast, is_top_level: bool) -> Result<(), CompilerError> {
        match &ast.kind {
            AstKind::Define { name, value } => {
                if !is_top_level {
                    return Err(CompilerError::DefineNotAtTopLevel);
                }
                self.prepare_module(value, false)?;
                let current_module = self
                    .heap
                    .modules
                    .source_to_id(&self.module_source)
                    .and_then(|id| self.heap.modules.get_mut(id))
                    .ok_or_else(|| CompilerError::ModuleNotFound(self.module_source.clone()))?;
                current_module.declare(*name);
                self.declared_symbols.insert(*name);
            }
            AstKind::Set { name: _, value } => {
                self.prepare_module(value, false)?;
            }
            AstKind::Import { module, alias } => {
                if !is_top_level {
                    return Err(CompilerError::ImportNotAtTopLevel);
                }
                let Some(current_id) = self.heap.modules.source_to_id(&self.module_source) else {
                    return Err(CompilerError::ModuleNotFound(self.module_source.clone()));
                };
                if matches!(module, ModuleSource::Internal(_))
                    && self.heap.modules.source_to_id(module).is_none()
                {
                    return Err(CompilerError::ModuleNotFound(module.clone()));
                }
                let current_module = self
                    .heap
                    .modules
                    .get_mut(current_id)
                    .expect("checked module exists");
                match current_module.get_import(*alias) {
                    Some(existing) if existing == module => {}
                    None => {
                        current_module.import(*alias, module.clone());
                    }
                    Some(existing) => {
                        return Err(CompilerError::ImportAliasConflict {
                            alias: *alias,
                            existing: existing.clone(),
                            new: module.clone(),
                        });
                    }
                }
            }
            AstKind::TopLevel(exprs) => {
                for expr in exprs {
                    self.prepare_module(expr, is_top_level)?;
                }
            }
            AstKind::Begin(exprs) | AstKind::And(exprs) | AstKind::Or(exprs) => {
                for expr in exprs {
                    self.prepare_module(expr, false)?;
                }
            }
            AstKind::Eval { func, args } => {
                self.prepare_module(func, false)?;
                for arg in args {
                    self.prepare_module(arg, false)?;
                }
            }
            AstKind::If {
                pred,
                then_branch,
                else_branch,
            } => {
                self.prepare_module(pred, false)?;
                self.prepare_module(then_branch, false)?;
                if let Some(else_branch) = else_branch {
                    self.prepare_module(else_branch, false)?;
                }
            }
            AstKind::When { pred, body } | AstKind::While { pred, body } => {
                self.prepare_module(pred, false)?;
                for expr in body {
                    self.prepare_module(expr, false)?;
                }
            }
            AstKind::Lambda { body, .. } => {
                for expr in body {
                    self.prepare_module(expr, false)?;
                }
            }
            AstKind::Let { bindings, body } => {
                for (_, expr) in bindings {
                    self.prepare_module(expr, false)?;
                }
                for expr in body {
                    self.prepare_module(expr, false)?;
                }
            }
            AstKind::Const(_) | AstKind::Lookup { .. } => {}
        }
        Ok(())
    }

    fn push(&mut self, instruction: Instruction) -> usize {
        let instructions = &mut self.current_scope_mut().instructions;
        let idx = instructions.len();
        instructions.push(instruction);
        idx
    }

    fn resolve_capture(&mut self, scope_idx: usize, name: Symbol) -> Option<usize> {
        let parent_idx = scope_idx.checked_sub(1)?;
        let scope = &self.scopes[parent_idx];
        let source = if let Some(local_idx) = scope.find_local(name) {
            UpvalueSource::Local(local_idx)
        } else {
            let parent_capture_idx = self.resolve_capture(parent_idx, name)?;
            UpvalueSource::Capture(parent_capture_idx)
        };
        Some(self.scopes[scope_idx].add_capture(name, source))
    }

    fn compile_one(&mut self, ast: &Ast, tail_call: bool) -> Result<(), CompilerError> {
        match &ast.kind {
            AstKind::Begin(exprs) | AstKind::TopLevel(exprs) => {
                return self.compile_begin(exprs.as_slice(), tail_call);
            }
            AstKind::And(exprs) => {
                self.compile_short_circuit(
                    exprs.as_slice(),
                    Val::TRUE,
                    Instruction::JumpIfFalseOrPop,
                    tail_call,
                )?;
                return Ok(());
            }
            AstKind::Or(exprs) => {
                self.compile_short_circuit(
                    exprs.as_slice(),
                    Val::FALSE,
                    Instruction::JumpIfTrueOrPop,
                    tail_call,
                )?;
                return Ok(());
            }
            AstKind::If {
                pred,
                then_branch,
                else_branch,
            } => {
                self.compile_if(pred, then_branch, else_branch.as_deref(), tail_call)?;
                return Ok(());
            }
            AstKind::When { pred, body } => {
                self.compile_when(pred, body, tail_call)?;
                return Ok(());
            }
            AstKind::While { pred, body } => self.compile_while(pred, body)?,
            AstKind::Const(val) => self.compile_const(*val),
            AstKind::Eval { func, args } => self.compile_eval(func, args.as_slice())?,
            AstKind::Define { name, value } => {
                self.compile_one(value, false)?;
                let slot = self
                    .heap
                    .modules
                    .source_to_id(&self.module_source)
                    .and_then(|id| self.heap.modules.get_mut(id))
                    .ok_or_else(|| CompilerError::ModuleNotFound(self.module_source.clone()))?
                    .declare(*name);
                self.push(Instruction::Define(slot));
            }
            AstKind::Set { name, value } => self.compile_set(*name, value)?,
            AstKind::Lookup { module_alias, name } => {
                self.compile_lookup(*module_alias, *name)?;
            }
            AstKind::Lambda {
                name,
                parameters,
                body,
            } => self.compile_lambda(*name, parameters.clone(), body)?,
            AstKind::Let { bindings, body } => return self.compile_let(bindings, body, tail_call),
            AstKind::Import { module, .. } => {
                if matches!(module, ModuleSource::File(_)) {
                    let (module_handle, _) = self.heap.modules.get_or_create(module);
                    self.push(Instruction::EnsureLoaded(module_handle));
                }
                self.compile_const(Val::NIL);
            }
        }
        if tail_call {
            self.push(Instruction::Return);
        }
        Ok(())
    }

    fn compile_eval(&mut self, func: &Ast, args: &[Ast]) -> Result<(), CompilerError> {
        self.compile_one(func, false)?;
        for arg in args {
            self.compile_one(arg, false)?;
        }
        self.push(Instruction::Eval(args.len()));
        Ok(())
    }

    fn compile_set(&mut self, name: Symbol, value: &Ast) -> Result<(), CompilerError> {
        self.compile_one(value, false)?;
        // 1. Local variables
        if let Some(local_idx) = self.current_scope().find_local(name) {
            self.push(Instruction::SetLocal(local_idx));
            self.push(Instruction::PushConst(Val::NIL));
            return Ok(());
        }

        // 2. Enclosing lexical scope (closure capture)
        let scope_idx = self.scopes.len() - 1;
        if let Some(upvalue_idx) = self.resolve_capture(scope_idx, name) {
            self.push(Instruction::SetUpvalue(upvalue_idx));
            return Ok(());
        }

        // 3. Set in local module.
        let slot = self
            .heap
            .modules
            .source_to_id(&self.module_source)
            .and_then(|id| self.heap.modules.get_mut(id))
            .ok_or_cold(|| CompilerError::ModuleNotFound(self.module_source.clone()))?
            .declare(name);
        self.push(Instruction::Set(slot));
        Ok(())
    }

    fn compile_lookup(
        &mut self,
        module_alias: Option<Symbol>,
        name: Symbol,
    ) -> Result<(), CompilerError> {
        // 1. Lookup from module
        if let Some(alias) = module_alias {
            let current_module = self
                .heap
                .modules
                .source_to_id(&self.module_source)
                .and_then(|id| self.heap.modules.get(id))
                .ok_or_else(|| CompilerError::ModuleNotFound(self.module_source.clone()))?;
            let module_source = current_module.get_import(alias).cloned().ok_or_else(|| {
                CompilerError::ImportNotFound {
                    module: self.module_source.clone(),
                    alias,
                }
            })?;
            let (module_handle, module) = self.heap.modules.get_or_create(&module_source);
            if module.is_frozen()
                && let Some(val) = module.get(name)
            {
                self.push(Instruction::PushConst(val));
                return Ok(());
            }
            let slot = module.declare(name);
            self.push(Instruction::Lookup(module_handle, slot));
            return Ok(());
        }

        // 2. Local variables
        if let Some(local_idx) = self.current_scope().find_local(name) {
            self.push(Instruction::LookupLocal(local_idx));
            return Ok(());
        }

        // 3. Enclosing lexical scope (closure capture)
        let scope_idx = self.scopes.len() - 1;
        if let Some(upvalue_idx) = self.resolve_capture(scope_idx, name) {
            self.push(Instruction::LookupUpvalue(upvalue_idx));
            return Ok(());
        }

        // 4. Module lookup: local module, fallback to global if defined there, otherwise local module.
        let current_module = self
            .heap
            .modules
            .source_to_id(&self.module_source)
            .and_then(|id| self.heap.modules.get(id))
            .ok_or_else(|| CompilerError::ModuleNotFound(self.module_source.clone()))?;
        let target_module =
            if current_module.get(name).is_some() || self.declared_symbols.contains(&name) {
                self.module_source.clone()
            } else if self
                .heap
                .modules
                .get(self.heap.modules.global_module())
                .is_some_and(|global| global.get(name).is_some())
            {
                ModuleSource::GLOBAL
            } else {
                self.module_source.clone()
            };
        let (module_handle, module) = self
            .heap
            .modules
            .source_to_id(&target_module)
            .and_then(|id| Some((id, self.heap.modules.get_mut(id)?)))
            .ok_or_else(|| CompilerError::ModuleNotFound(target_module.clone()))?;
        if module.is_frozen()
            && let Some(val) = module.get(name)
        {
            self.push(Instruction::PushConst(val));
            return Ok(());
        }
        let slot = module.declare(name);
        self.push(Instruction::Lookup(module_handle, slot));
        Ok(())
    }

    fn compile_const(&mut self, val: Val) {
        self.push(Instruction::PushConst(val));
    }

    fn compile_begin(&mut self, exprs: &[Ast], tail_call: bool) -> Result<(), CompilerError> {
        match exprs {
            [] => {
                self.push(Instruction::PushConst(Val::NIL));
                if tail_call {
                    self.push(Instruction::Return);
                }
            }
            [expr] => self.compile_one(expr, tail_call)?,
            [leading_exprs @ .., final_expr] => {
                for expr in leading_exprs {
                    self.compile_one(expr, false)?;
                }
                if !tail_call {
                    self.push(Instruction::Pop(leading_exprs.len()));
                }
                self.compile_one(final_expr, tail_call)?;
            }
        }
        Ok(())
    }

    fn compile_short_circuit(
        &mut self,
        exprs: &[Ast],
        empty_val: Val,
        make_jump: fn(usize) -> Instruction,
        tail_call: bool,
    ) -> Result<(), CompilerError> {
        match exprs {
            [] => {
                self.push(Instruction::PushConst(empty_val));
                if tail_call {
                    self.push(Instruction::Return);
                }
            }
            [expr] => self.compile_one(expr, tail_call)?,
            [leading_exprs @ .., final_expr] => {
                let mut jump_indices = Vec::with_capacity(leading_exprs.len());
                for expr in leading_exprs {
                    self.compile_one(expr, false)?;
                    jump_indices.push(self.push(make_jump(0)));
                }
                self.compile_one(final_expr, tail_call)?;
                let target = if tail_call {
                    if !matches!(
                        self.current_scope().instructions.last(),
                        Some(Instruction::Return)
                    ) {
                        self.push(Instruction::Return);
                    }
                    self.current_scope().instructions.len() - 1
                } else {
                    self.current_scope().instructions.len()
                };
                for jump_idx in jump_indices {
                    self.current_scope_mut().instructions[jump_idx] =
                        make_jump(target - jump_idx - 1);
                }
            }
        }
        Ok(())
    }

    fn compile_if(
        &mut self,
        pred: &Ast,
        then_branch: &Ast,
        else_branch: Option<&Ast>,
        tail_call: bool,
    ) -> Result<(), CompilerError> {
        // Predicate
        self.compile_one(pred, false)?;
        let else_jump_idx = self.push(Instruction::JumpIfNot(0));

        // Then branch
        self.compile_one(then_branch, tail_call)?;
        let end_jump_idx = self.current_scope().instructions.len();
        if !tail_call {
            self.push(Instruction::Jump(0));
        }
        let else_start = self.current_scope().instructions.len();

        // Else Branch
        let nil_else = Ast {
            kind: AstKind::Const(Val::NIL),
            span: (0..0).into(),
        };
        self.compile_one(else_branch.unwrap_or(&nil_else), tail_call)?;

        // Jump offsets are relative to the instruction after the jump.
        let end = self.current_scope().instructions.len();
        self.current_scope_mut().instructions[else_jump_idx] =
            Instruction::JumpIfNot(else_start - else_jump_idx - 1);
        if !tail_call {
            let end_jump_offset = end as isize - end_jump_idx as isize - 1;
            self.current_scope_mut().instructions[end_jump_idx] =
                Instruction::Jump(end_jump_offset);
        }
        Ok(())
    }

    fn compile_when(
        &mut self,
        pred: &Ast,
        body: &[Ast],
        tail_call: bool,
    ) -> Result<(), CompilerError> {
        if body.is_empty() {
            self.compile_one(pred, false)?;
            if !tail_call {
                self.push(Instruction::Pop(1));
            }
            self.push(Instruction::PushConst(Val::NIL));
            if tail_call {
                self.push(Instruction::Return);
            }
            return Ok(());
        }

        // Predicate
        self.compile_one(pred, false)?;
        let else_jump_idx = self.push(Instruction::JumpIfNot(0));

        // Body
        self.compile_begin(body, tail_call)?;
        let end_jump_idx = self.current_scope().instructions.len();
        if !tail_call {
            self.push(Instruction::Jump(0));
        }
        let else_start = self.current_scope().instructions.len();

        // False branch returns nil
        self.push(Instruction::PushConst(Val::NIL));
        if tail_call {
            self.push(Instruction::Return);
        }

        // Jump offsets are relative to the instruction after the jump.
        let end = self.current_scope().instructions.len();
        self.current_scope_mut().instructions[else_jump_idx] =
            Instruction::JumpIfNot(else_start - else_jump_idx - 1);
        if !tail_call {
            let end_jump_offset = end as isize - end_jump_idx as isize - 1;
            self.current_scope_mut().instructions[end_jump_idx] =
                Instruction::Jump(end_jump_offset);
        }
        Ok(())
    }

    fn compile_while(&mut self, pred: &Ast, body: &[Ast]) -> Result<(), CompilerError> {
        let start_idx = self.current_scope().instructions.len();
        self.compile_one(pred, false)?;
        let exit_jump_idx = self.push(Instruction::JumpIfNot(0));
        for expr in body {
            self.compile_one(expr, false)?;
        }
        if !body.is_empty() {
            self.push(Instruction::Pop(body.len()));
        }
        let loop_back_idx = self.current_scope().instructions.len();
        let end_idx = loop_back_idx + 1;
        self.push(Instruction::Jump(start_idx as isize - end_idx as isize));
        self.current_scope_mut().instructions[exit_jump_idx] =
            Instruction::JumpIfNot(loop_back_idx - exit_jump_idx);
        self.push(Instruction::PushConst(Val::NIL));
        Ok(())
    }

    fn compile_let(
        &mut self,
        bindings: &[(Symbol, Ast)],
        body: &[Ast],
        tail_call: bool,
    ) -> Result<(), CompilerError> {
        for (name, expr) in bindings {
            self.compile_one(expr, false)?;
            let idx = self.current_scope_mut().push_local(*name);
            self.push(Instruction::SetLocal(idx));
        }
        self.compile_begin(body, tail_call)?;
        self.current_scope_mut().pop_locals(bindings.len());
        Ok(())
    }

    fn compile_lambda(
        &mut self,
        name: Option<Symbol>,
        parameters: Vec<Symbol>,
        body: &[Ast],
    ) -> Result<(), CompilerError> {
        self.scopes.push(FunctionScope::new(parameters));
        let compile_result = self.compile_begin(body, true);
        let scope = self.scopes.pop().expect("pushed lambda scope must exist");
        compile_result?;

        let bytecode_function = scope.into_bytecode(self.module_handle, name);
        let has_captures = !bytecode_function.captures().is_empty();
        let handle = self.heap.bytecode_functions.insert(bytecode_function)?;
        if has_captures {
            self.push(Instruction::MakeClosure(handle));
        } else {
            self.compile_const(Val::bytecode_function(handle));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Heap, Module, symbol, val::ValRepr};

    #[test]
    fn lookup_parameter_emits_lookup_local() {
        let mut heap = Heap::default();
        let ast = Ast::parse_in(ModuleSource::USER, "b", &mut heap).unwrap();
        let bytecode = Compiler::new(
            ModuleSource::USER,
            &mut heap,
            vec![symbol!("a"), symbol!("b")],
        )
        .compile(&ast)
        .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[Instruction::LookupLocal(1), Instruction::Return]
        );
    }

    #[test]
    fn lookup_defined_only_in_global_module_emits_global_lookup() {
        let mut heap = Heap::default();
        heap.modules
            .get_or_create(&ModuleSource::GLOBAL)
            .1
            .insert(symbol!("+"), Val::int(0));
        let ast = Ast::parse_in(ModuleSource::USER, "+", &mut heap).unwrap();
        let bytecode = Compiler::new(
            ModuleSource::USER,
            &mut heap,
            vec![symbol!("a"), symbol!("b")],
        )
        .compile(&ast)
        .unwrap();
        let slot = heap
            .modules
            .source_to_id(&ModuleSource::GLOBAL)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.global_module(), slot),
                Instruction::Return
            ]
        );
    }

    #[test]
    fn lookup_defined_in_local_and_global_module_emits_local_lookup() {
        let mut heap = Heap::default();
        heap.modules
            .insert(Module::new(ModuleSource::GLOBAL).with_values([(symbol!("+"), Val::int(0))]));
        heap.modules
            .insert(Module::new(ModuleSource::USER).with_values([(symbol!("+"), Val::int(1))]));
        let ast = Ast::parse_in(ModuleSource::USER, "+", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&ast)
            .unwrap();
        let slot = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), slot),
                Instruction::Return
            ]
        );
    }

    #[test]
    fn lookup_undefined_symbol_emits_local_lookup() {
        let mut heap = Heap::default();
        heap.modules.insert(Module::new(ModuleSource::GLOBAL));
        let ast = Ast::parse_in(ModuleSource::USER, "x", &mut heap).unwrap();
        let bytecode = Compiler::new(
            ModuleSource::USER,
            &mut heap,
            vec![symbol!("a"), symbol!("b")],
        )
        .compile(&ast)
        .unwrap();
        let slot = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("x"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), slot),
                Instruction::Return
            ]
        );
    }

    fn ast(kind: AstKind) -> Ast {
        Ast {
            kind,
            span: (0..0).into(),
        }
    }

    #[test]
    fn duplicate_parameter_lookup_binds_to_innermost_local() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "a", &mut heap).unwrap();
        let bytecode = Compiler::new(
            ModuleSource::USER,
            &mut heap,
            vec![symbol!("a"), symbol!("b"), symbol!("a")],
        )
        .compile(&expr)
        .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[Instruction::LookupLocal(2), Instruction::Return]
        );
    }

    #[test]
    fn constant_at_tail_emits_push_and_return() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "42", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[Instruction::PushConst(Val::int(42)), Instruction::Return]
        );
    }

    #[test]
    fn empty_begin_emits_nil_constant() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(begin)", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[Instruction::PushConst(Val::NIL), Instruction::Return]
        );
    }

    #[test]
    fn non_tail_begin_pops_intermediate_values() {
        let expr = ast(AstKind::Eval {
            func: Box::new(ast(AstKind::Lookup {
                module_alias: None,
                name: symbol!("+"),
            })),
            args: vec![ast(AstKind::Begin(vec![
                ast(AstKind::Const(Val::int(1))),
                ast(AstKind::Const(Val::int(2))),
                ast(AstKind::Const(Val::int(3))),
            ]))],
        });
        let mut heap = Heap::default();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let plus = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), plus),
                Instruction::PushConst(Val::int(1)),
                Instruction::PushConst(Val::int(2)),
                Instruction::Pop(2),
                Instruction::PushConst(Val::int(3)),
                Instruction::Eval(1),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn empty_and_emits_true_constant() {
        let mut heap = Heap::default();
        let empty = Ast::parse_in(ModuleSource::USER, "(and)", &mut heap).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleSource::USER, &mut heap)
                .compile(&empty)
                .unwrap()
                .instructions()
                .as_ref(),
            &[Instruction::PushConst(Val::TRUE), Instruction::Return]
        );
    }

    #[test]
    fn single_arg_and_compiles_inner_expression() {
        let mut heap = Heap::default();
        let single = Ast::parse_in(ModuleSource::USER, "(and 1)", &mut heap).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleSource::USER, &mut heap)
                .compile(&single)
                .unwrap()
                .instructions()
                .as_ref(),
            &[Instruction::PushConst(Val::int(1)), Instruction::Return]
        );
    }

    #[test]
    fn tail_and_emits_short_circuit_jumps() {
        let mut heap = Heap::default();
        let tail = Ast::parse_in(ModuleSource::USER, "(and 1 2 3)", &mut heap).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleSource::USER, &mut heap)
                .compile(&tail)
                .unwrap()
                .instructions()
                .as_ref(),
            &[
                Instruction::PushConst(Val::int(1)),
                Instruction::JumpIfFalseOrPop(3),
                Instruction::PushConst(Val::int(2)),
                Instruction::JumpIfFalseOrPop(1),
                Instruction::PushConst(Val::int(3)),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn non_tail_and_emits_short_circuit_jumps() {
        let mut heap = Heap::default();
        let non_tail = Ast::parse_in(ModuleSource::USER, "(+ (and 1 2))", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&non_tail)
            .unwrap();
        let plus = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), plus),
                Instruction::PushConst(Val::int(1)),
                Instruction::JumpIfFalseOrPop(1),
                Instruction::PushConst(Val::int(2)),
                Instruction::Eval(1),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn empty_or_emits_false_constant() {
        let mut heap = Heap::default();
        let empty = Ast::parse_in(ModuleSource::USER, "(or)", &mut heap).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleSource::USER, &mut heap)
                .compile(&empty)
                .unwrap()
                .instructions()
                .as_ref(),
            &[Instruction::PushConst(Val::FALSE), Instruction::Return]
        );
    }

    #[test]
    fn single_arg_or_compiles_inner_expression() {
        let mut heap = Heap::default();
        let single = Ast::parse_in(ModuleSource::USER, "(or 1)", &mut heap).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleSource::USER, &mut heap)
                .compile(&single)
                .unwrap()
                .instructions()
                .as_ref(),
            &[Instruction::PushConst(Val::int(1)), Instruction::Return]
        );
    }

    #[test]
    fn tail_or_emits_short_circuit_jumps() {
        let mut heap = Heap::default();
        let tail = Ast::parse_in(ModuleSource::USER, "(or #false 2 3)", &mut heap).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleSource::USER, &mut heap)
                .compile(&tail)
                .unwrap()
                .instructions()
                .as_ref(),
            &[
                Instruction::PushConst(Val::FALSE),
                Instruction::JumpIfTrueOrPop(3),
                Instruction::PushConst(Val::int(2)),
                Instruction::JumpIfTrueOrPop(1),
                Instruction::PushConst(Val::int(3)),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn non_tail_or_emits_short_circuit_jumps() {
        let mut heap = Heap::default();
        let non_tail = Ast::parse_in(ModuleSource::USER, "(+ (or #false 2))", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&non_tail)
            .unwrap();
        let plus = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), plus),
                Instruction::PushConst(Val::FALSE),
                Instruction::JumpIfTrueOrPop(1),
                Instruction::PushConst(Val::int(2)),
                Instruction::Eval(1),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn if_without_else_defaults_else_branch_to_nil() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(if #true 1)", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::TRUE),
                Instruction::JumpIfNot(2),
                Instruction::PushConst(Val::int(1)),
                Instruction::Return,
                Instruction::PushConst(Val::NIL),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn tail_if_emits_return_in_both_branches_without_trailing_jump() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(if #true 1 2)", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::TRUE),
                Instruction::JumpIfNot(2),
                Instruction::PushConst(Val::int(1)),
                Instruction::Return,
                Instruction::PushConst(Val::int(2)),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn non_tail_if_jumps_over_else_branch_after_then() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(+ (if #true 1 2))", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let plus = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), plus),
                Instruction::PushConst(Val::TRUE),
                Instruction::JumpIfNot(2),
                Instruction::PushConst(Val::int(1)),
                Instruction::Jump(1),
                Instruction::PushConst(Val::int(2)),
                Instruction::Eval(1),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn while_with_no_body_has_jumps() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(+ (while #true))", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let plus = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), plus),
                Instruction::PushConst(Val::TRUE),
                Instruction::JumpIfNot(1),
                Instruction::Jump(-3),
                Instruction::PushConst(Val::NIL),
                Instruction::Eval(1),
                Instruction::Return,
            ],
        );
    }

    #[test]
    fn while_with_body_has_jumps() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(+ (while #true 1 2 3))", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let plus = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), plus),
                Instruction::PushConst(Val::TRUE),
                Instruction::JumpIfNot(5),
                Instruction::PushConst(Val::int(1)),
                Instruction::PushConst(Val::int(2)),
                Instruction::PushConst(Val::int(3)),
                Instruction::Pop(3),
                Instruction::Jump(-7),
                Instruction::PushConst(Val::NIL),
                Instruction::Eval(1),
                Instruction::Return,
            ],
        );
    }

    #[test]
    fn call_emits_func_then_args_then_eval() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(+ 1 2)", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let plus = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), plus),
                Instruction::PushConst(Val::int(1)),
                Instruction::PushConst(Val::int(2)),
                Instruction::Eval(2),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn lambda_compiles_body_with_its_own_parameters() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(lambda (x y) (+ x y))", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let [
            Instruction::PushConst(Val(ValRepr::BytecodeFunction(handle))),
            Instruction::Return,
        ] = bytecode.instructions().as_ref()
        else {
            panic!(
                "expected PushConst(BytecodeFunction), got {:?}",
                bytecode.instructions()
            );
        };
        let user_handle = heap.modules.source_to_id(&ModuleSource::USER).unwrap();
        let plus = heap
            .modules
            .get(user_handle)
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(
            heap.bytecode_functions.get(*handle).unwrap(),
            &BytecodeFunctionBuilder {
                parameters: vec![symbol!("x"), symbol!("y")],
                instructions: vec![
                    Instruction::Lookup(heap.modules.user_module(), plus),
                    Instruction::LookupLocal(0),
                    Instruction::LookupLocal(1),
                    Instruction::Eval(2),
                    Instruction::Return,
                ],
                ..BytecodeFunctionBuilder::new(user_handle)
            }
            .build()
        );
    }

    #[test]
    fn lambda_inherits_module_from_enclosing_compiler() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (x) (lambda (y) (+ z y)))",
            &mut heap,
        )
        .unwrap();
        let module = ModuleSource::file("examples/math.tl");
        let bytecode = Compiler::for_module(module.clone(), &mut heap)
            .compile(&expr)
            .unwrap();
        let [
            Instruction::PushConst(Val(ValRepr::BytecodeFunction(outer_handle))),
            Instruction::Return,
        ] = bytecode.instructions().as_ref()
        else {
            panic!(
                "expected outer bytecode function, got {:?}",
                bytecode.instructions()
            );
        };
        let module_handle = heap.modules.source_to_id(&module).unwrap();
        let outer = heap.bytecode_functions.get(*outer_handle).unwrap();
        assert_eq!(outer.module_handle(), module_handle);
        let [
            Instruction::PushConst(Val(ValRepr::BytecodeFunction(inner_handle))),
            Instruction::Return,
        ] = outer.instructions().as_ref()
        else {
            panic!(
                "expected inner bytecode function, got {:?}",
                outer.instructions()
            );
        };
        let mod_ref = heap.modules.get(module_handle).unwrap();
        let plus = mod_ref.slot(symbol!("+")).unwrap();
        let z = mod_ref.slot(symbol!("z")).unwrap();
        assert_eq!(
            heap.bytecode_functions.get(*inner_handle).unwrap(),
            &BytecodeFunctionBuilder {
                parameters: vec![symbol!("y")],
                instructions: vec![
                    Instruction::Lookup(module_handle, plus),
                    Instruction::Lookup(module_handle, z),
                    Instruction::LookupLocal(0),
                    Instruction::Eval(2),
                    Instruction::Return,
                ],
                ..BytecodeFunctionBuilder::new(module_handle)
            }
            .build()
        );
    }

    fn collect_closures(
        bytecode: &BytecodeFunction,
        heap: &Heap,
    ) -> Vec<(Option<Symbol>, Vec<UpvalueSource>)> {
        let mut closures = Vec::new();
        for instr in bytecode.instructions().iter() {
            match instr {
                Instruction::PushConst(Val(ValRepr::BytecodeFunction(handle))) => {
                    let func = heap.bytecode_functions.get(*handle).unwrap();
                    assert!(
                        func.captures().is_empty(),
                        "non-closure BytecodeFunction should not have captures"
                    );
                    closures.extend(collect_closures(func, heap));
                }
                Instruction::MakeClosure(handle) => {
                    let func = heap.bytecode_functions.get(*handle).unwrap();
                    closures.extend(collect_closures(func, heap));
                    closures.push((func.name(), func.captures().to_vec()));
                }
                _ => {}
            }
        }
        closures
    }

    #[test]
    fn capturing_lambda_emits_make_closure_and_lookup_upvalue() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (x y) (lambda (z) (+ y x y z)))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let [
            Instruction::PushConst(Val(ValRepr::BytecodeFunction(outer_handle))),
            Instruction::Return,
        ] = bytecode.instructions().as_ref()
        else {
            panic!(
                "expected outer bytecode function: {:?}",
                bytecode.instructions()
            );
        };
        let outer = heap.bytecode_functions.get(*outer_handle).unwrap();
        let [Instruction::MakeClosure(inner_handle), Instruction::Return] =
            outer.instructions().as_ref()
        else {
            panic!(
                "expected MakeClosure in outer body: {:?}",
                outer.instructions()
            );
        };
        let inner = heap.bytecode_functions.get(*inner_handle).unwrap();
        assert_eq!(
            inner.captures(),
            &[UpvalueSource::Local(1), UpvalueSource::Local(0)]
        );
        let plus = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(
            inner.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), plus),
                Instruction::LookupUpvalue(0),
                Instruction::LookupUpvalue(1),
                Instruction::LookupUpvalue(0),
                Instruction::LookupLocal(0),
                Instruction::Eval(4),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn lambda_capturing_outer_parameter_identifies_local_capture() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (x) (lambda (y) (+ x y)))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode, &heap),
            vec![(None, vec![UpvalueSource::Local(0)])]
        );
    }

    #[test]
    fn lambda_capturing_multiple_parameters_records_indices_and_deduplicates() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (x y z) (lambda () (+ z x z)))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode, &heap),
            vec![(None, vec![UpvalueSource::Local(2), UpvalueSource::Local(0)])]
        );
    }

    #[test]
    fn nested_closures_propagate_captures_through_intermediate_lambdas() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (a) (lambda (b) (lambda (c) (+ a b c))))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode, &heap),
            vec![
                (
                    None,
                    vec![UpvalueSource::Capture(0), UpvalueSource::Local(0)]
                ),
                (None, vec![UpvalueSource::Local(0)]),
            ]
        );
    }

    #[test]
    fn nested_closure_deduplicates_capture_also_used_by_middle_lambda() {
        for source in [
            "(lambda (a) (lambda (b) (+ a ((lambda (c) (+ a b c)) 1))))",
            "(lambda (a) (lambda (b) (+ ((lambda (c) (+ a b c)) 1) a)))",
        ] {
            let mut heap = Heap::default();
            let expr = Ast::parse_in(ModuleSource::USER, source, &mut heap).unwrap();
            let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
                .compile(&expr)
                .unwrap();
            assert_eq!(
                collect_closures(&bytecode, &heap),
                vec![
                    (
                        None,
                        vec![UpvalueSource::Capture(0), UpvalueSource::Local(0)]
                    ),
                    (None, vec![UpvalueSource::Local(0)]),
                ],
                "{source}"
            );
        }
    }

    #[test]
    fn deeply_nested_closure_propagates_through_multiple_empty_intermediate_lambdas() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (a) (lambda () (lambda () (lambda () a))))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode, &heap),
            vec![
                (None, vec![UpvalueSource::Capture(0)]),
                (None, vec![UpvalueSource::Capture(0)]),
                (None, vec![UpvalueSource::Local(0)]),
            ]
        );
    }

    #[test]
    fn shadowed_parameter_is_not_captured_from_outer_lambda() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (x) (lambda (x) (+ x 1)))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert!(
            collect_closures(&bytecode, &heap).is_empty(),
            "shadowed parameter should not produce a closure"
        );
    }

    #[test]
    fn nested_lambda_captures_innermost_shadowing_parameter() {
        let mut heap = Heap::default();
        let three_level = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (x) (lambda (x) (lambda () x)))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&three_level)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode, &heap),
            vec![(None, vec![UpvalueSource::Local(0)])]
        );
    }

    #[test]
    fn duplicate_outer_parameter_captures_innermost_slot() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (x x) (lambda () x))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode, &heap),
            vec![(None, vec![UpvalueSource::Local(1)])]
        );
    }

    #[test]
    fn outer_parameter_shadows_module_global_for_capture() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            "(define x 10) (lambda (x) (lambda () x))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode, &heap),
            vec![(None, vec![UpvalueSource::Local(0)])]
        );
    }

    #[test]
    fn qualified_lookup_does_not_capture_same_named_outer_parameter() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            r#"(import "lib/math.tl" as x) (lambda (x) (lambda () x.y))"#,
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert!(
            collect_closures(&bytecode, &heap).is_empty(),
            "qualified module lookup should not capture outer parameter"
        );
    }

    #[test]
    fn named_inner_lambda_and_sibling_closures_record_each_closure() {
        let mut heap = Heap::default();
        let expr = ast(AstKind::Define {
            name: symbol!("outer"),
            value: Box::new(ast(AstKind::Lambda {
                name: Some(symbol!("outer")),
                parameters: vec![symbol!("x"), symbol!("y")],
                body: vec![
                    ast(AstKind::Lambda {
                        name: Some(symbol!("get-x")),
                        parameters: vec![],
                        body: vec![ast(AstKind::Lookup {
                            module_alias: None,
                            name: symbol!("x"),
                        })],
                    }),
                    ast(AstKind::Lambda {
                        name: None,
                        parameters: vec![],
                        body: vec![ast(AstKind::Lookup {
                            module_alias: None,
                            name: symbol!("y"),
                        })],
                    }),
                ],
            })),
        });
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode, &heap),
            vec![
                (Some(symbol!("get-x")), vec![UpvalueSource::Local(0)]),
                (None, vec![UpvalueSource::Local(1)]),
            ]
        );
    }

    #[test]
    fn captures_are_detected_across_all_expression_forms() {
        for source in [
            "(lambda (x) (lambda () (if x 1 2)))",
            "(lambda (x) (lambda () (if #true x 2)))",
            "(lambda (x) (lambda () (if #true 1 x)))",
            "(lambda (x) (lambda () (begin 1 x)))",
            "(lambda (x) (lambda () (and #true x)))",
            "(lambda (x) (lambda () (or #false x)))",
            "(lambda (x) (lambda () (x 1)))",
            "(define y 1) (lambda (x) (lambda () (set! y x)))",
        ] {
            let mut heap = Heap::default();
            let expr = Ast::parse_in(ModuleSource::USER, source, &mut heap).unwrap();
            let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
                .compile(&expr)
                .unwrap();
            assert_eq!(
                collect_closures(&bytecode, &heap),
                vec![(None, vec![UpvalueSource::Local(0)])],
                "{source}"
            );
        }
    }

    #[test]
    fn file_module_with_closure_emits_make_closure() {
        let mut heap = Heap::default();
        let file_mod = ModuleSource::file("lib/closure.tl");
        let expr = Ast::parse_in(
            file_mod.clone(),
            "(define (adder x) (lambda (y) (+ x y)))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(file_mod, &mut heap)
            .compile_module(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode, &heap),
            vec![(None, vec![UpvalueSource::Local(0)])]
        );
    }

    #[test]
    fn define_emits_define_instruction() {
        let expr = ast(AstKind::Define {
            name: symbol!("x"),
            value: Box::new(ast(AstKind::Const(Val::int(1)))),
        });
        let mut heap = Heap::default();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let x = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("x"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::int(1)),
                Instruction::Define(x),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn compiling_in_missing_module_creates_module_entry() {
        let mut heap = Heap::default();
        let module_source = ModuleSource::file("examples/new_mod.tl");
        assert!(
            heap.modules
                .source_to_id(&module_source)
                .and_then(|id| heap.modules.get(id))
                .is_none()
        );

        Compiler::for_module(module_source.clone(), &mut heap);
        assert!(
            heap.modules
                .source_to_id(&module_source)
                .and_then(|id| heap.modules.get(id))
                .is_some()
        );
    }

    #[test]
    fn compiling_in_existing_module_preserves_existing_globals() {
        let mut heap = Heap::default();
        let existing = heap.symbols.intern("existing");
        let module_source = ModuleSource::file("examples/new_mod.tl");
        heap.modules
            .insert(Module::new(module_source.clone()).with_values([(existing, Val::int(7))]));

        Compiler::for_module(module_source.clone(), &mut heap);
        assert_eq!(
            heap.modules
                .source_to_id(&module_source)
                .and_then(|id| heap.modules.get(id))
                .unwrap()
                .get(existing),
            Some(Val::int(7))
        );
    }

    #[test]
    fn import_sets_alias_on_current_module_and_returns_nil() {
        let mut heap = Heap::default();
        let current = ModuleSource::internal(symbol!("user"));
        let expr = Ast::parse_in(
            current.clone(),
            r#"(import "path/to/file.tl" as f)"#,
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(current.clone(), &mut heap)
            .compile(&expr)
            .unwrap();

        let file_source = ModuleSource::file("path/to/file.tl");
        let file_handle = heap.modules.source_to_id(&file_source).unwrap();
        assert_eq!(
            heap.modules
                .source_to_id(&current)
                .and_then(|id| heap.modules.get(id))
                .unwrap()
                .get_import(symbol!("f")),
            Some(&file_source)
        );
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::EnsureLoaded(file_handle),
                Instruction::PushConst(Val::NIL),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn internal_import_sets_alias_and_returns_nil_without_ensure_loaded() {
        let mut heap = Heap::default();
        let math_source = ModuleSource::internal(symbol!("math"));
        heap.modules.insert(Module::new(math_source.clone()));
        let current = ModuleSource::USER;
        let expr = Ast::parse_in(current.clone(), "(import math as m)", &mut heap).unwrap();
        let bytecode = Compiler::for_module(current.clone(), &mut heap)
            .compile(&expr)
            .unwrap();

        assert_eq!(
            heap.modules
                .source_to_id(&current)
                .and_then(|id| heap.modules.get(id))
                .unwrap()
                .get_import(symbol!("m")),
            Some(&math_source)
        );
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[Instruction::PushConst(Val::NIL), Instruction::Return]
        );
    }

    #[test]
    fn internal_import_of_missing_module_returns_module_not_found() {
        let mut heap = Heap::default();
        let current = ModuleSource::USER;
        let expr = Ast::parse_in(current.clone(), "(import missing)", &mut heap).unwrap();
        let res = Compiler::for_module(current, &mut heap).compile(&expr);

        assert_eq!(
            res,
            Err(CompilerError::ModuleNotFound(ModuleSource::internal(
                symbol!("missing")
            )))
        );
    }

    #[test]
    fn import_returns_module_not_found_if_current_module_missing() {
        let mut heap = Heap::default();
        let current = ModuleSource::internal(symbol!("missing"));
        let expr = Ast::parse_in(
            current.clone(),
            r#"(import "path/to/file.tl" as f)"#,
            &mut heap,
        )
        .unwrap();
        let compiler = Compiler::for_module(current.clone(), &mut heap);
        let current_id = compiler.heap.modules.source_to_id(&current).unwrap();
        compiler.heap.modules.remove(current_id);

        assert_eq!(
            compiler.compile(&expr),
            Err(CompilerError::ModuleNotFound(current))
        );
    }

    #[test]
    fn initial_pass_declares_defines_without_overwriting_existing() {
        let mut heap = Heap::default();
        let existing = heap.symbols.intern("existing");
        let current = ModuleSource::USER;
        heap.modules
            .insert(Module::new(current.clone()).with_values([(existing, Val::int(99))]));

        let expr = Ast::parse_in(
            current.clone(),
            "(define existing 1) (define fresh 2)",
            &mut heap,
        )
        .unwrap();
        Compiler::for_module(current.clone(), &mut heap)
            .compile(&expr)
            .unwrap();

        let user_mod = heap
            .modules
            .get(heap.modules.source_to_id(&current).unwrap())
            .unwrap();
        assert_eq!(user_mod.get(existing), Some(Val::int(99)));
        assert!(user_mod.is_declared(symbol!("fresh")));
        assert_eq!(user_mod.get(symbol!("fresh")), None);
    }

    #[test]
    fn lookup_uses_current_module_for_defined_symbols_including_forward_refs() {
        let mut heap = Heap::default();
        let current = ModuleSource::file("examples/app.tl");
        let expr = Ast::parse_in(
            current.clone(),
            "(define f (lambda () g)) (define g 42) g",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(current.clone(), &mut heap)
            .compile(&expr)
            .unwrap();
        let instructions = bytecode.instructions();

        let current_handle = heap.modules.source_to_id(&current).unwrap();
        let g = heap
            .modules
            .get(current_handle)
            .unwrap()
            .slot(symbol!("g"))
            .unwrap();
        assert_eq!(instructions.last(), Some(&Instruction::Return));
        assert!(instructions.contains(&Instruction::Lookup(current_handle, g)));
        let ValRepr::BytecodeFunction(f_handle) = (match &instructions[0] {
            Instruction::PushConst(val) => val.repr(),
            other => panic!("expected PushConst, got {other:?}"),
        }) else {
            panic!("expected BytecodeFunction");
        };
        let f = heap.bytecode_functions.get(f_handle).unwrap();
        assert_eq!(
            f.instructions().as_ref(),
            &[Instruction::Lookup(current_handle, g), Instruction::Return]
        );
    }

    #[test]
    fn lookup_resolves_module_alias_via_imports() {
        let mut heap = Heap::default();
        let current = ModuleSource::USER;
        let expr = Ast::parse_in(
            current.clone(),
            r#"(import "lib/math.tl" as m) m.add"#,
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(current, &mut heap)
            .compile(&expr)
            .unwrap();

        let math_source = ModuleSource::file("lib/math.tl");
        let math_handle = heap.modules.source_to_id(&math_source).unwrap();
        let add = heap
            .modules
            .get(math_handle)
            .unwrap()
            .slot(symbol!("add"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::EnsureLoaded(math_handle),
                Instruction::PushConst(Val::NIL),
                Instruction::Lookup(math_handle, add),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn lookup_with_unknown_module_alias_returns_error() {
        let mut heap = Heap::default();
        let current = ModuleSource::USER;
        let expr = Ast::parse_in(current.clone(), "unknown.fn", &mut heap).unwrap();
        let res = Compiler::for_module(current.clone(), &mut heap).compile(&expr);

        assert_eq!(
            res,
            Err(CompilerError::ImportNotFound {
                module: current,
                alias: symbol!("unknown"),
            })
        );
    }

    #[test]
    fn import_after_lookup_is_resolved_by_initial_pass() {
        let mut heap = Heap::default();
        let current = ModuleSource::USER;
        let expr = Ast::parse_in(
            current.clone(),
            r#"(define f (lambda () m.add)) (import "lib/math.tl" as m)"#,
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(current, &mut heap)
            .compile(&expr)
            .unwrap();

        let ValRepr::BytecodeFunction(f_handle) = (match &bytecode.instructions()[0] {
            Instruction::PushConst(val) => val.repr(),
            other => panic!("expected PushConst, got {other:?}"),
        }) else {
            panic!("expected BytecodeFunction");
        };
        let math_source = ModuleSource::file("lib/math.tl");
        let math_handle = heap.modules.source_to_id(&math_source).unwrap();
        let add = heap
            .modules
            .get(math_handle)
            .unwrap()
            .slot(symbol!("add"))
            .unwrap();
        let f = heap.bytecode_functions.get(f_handle).unwrap();
        assert_eq!(
            f.instructions().as_ref(),
            &[Instruction::Lookup(math_handle, add), Instruction::Return]
        );
    }

    #[test]
    fn lookup_resolves_internal_module_alias_via_imports() {
        let mut heap = Heap::default();
        let math_source = ModuleSource::internal(symbol!("math"));
        heap.modules.insert(Module::new(math_source.clone()));
        let current = ModuleSource::USER;
        let expr = Ast::parse_in(current.clone(), "(import math as m) m.add", &mut heap).unwrap();
        let bytecode = Compiler::for_module(current, &mut heap)
            .compile(&expr)
            .unwrap();

        let math_handle = heap.modules.source_to_id(&math_source).unwrap();
        let add = heap
            .modules
            .get(math_handle)
            .unwrap()
            .slot(symbol!("add"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::NIL),
                Instruction::Lookup(math_handle, add),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn non_top_level_import_returns_error() {
        for source in [
            r#"(if #true (import "lib/math.tl"))"#,
            r#"(lambda () (import "lib/math.tl"))"#,
            r#"(define x (import "lib/math.tl"))"#,
            r#"(+ (import "lib/math.tl"))"#,
            r#"(begin (import "lib/math.tl"))"#,
            r#"(and (import "lib/math.tl"))"#,
            r#"(or (import "lib/math.tl"))"#,
            "(if #true (import math))",
        ] {
            let mut heap = Heap::default();
            let expr = Ast::parse_in(ModuleSource::USER, source, &mut heap).unwrap();
            let res = Compiler::for_module(ModuleSource::USER, &mut heap).compile(&expr);
            assert_eq!(res, Err(CompilerError::ImportNotAtTopLevel), "{source}");
        }

        let begin_import = ast(AstKind::Begin(vec![ast(AstKind::Import {
            module: ModuleSource::file("lib/math.tl"),
            alias: symbol!("math"),
        })]));
        let res =
            Compiler::for_module(ModuleSource::USER, &mut Heap::default()).compile(&begin_import);
        assert_eq!(res, Err(CompilerError::ImportNotAtTopLevel));
    }

    #[test]
    fn non_top_level_define_returns_error() {
        for source in [
            "(if #true (define x 1))",
            "(if #true 1 (define x 1))",
            "(if (define x 1) 1 2)",
            "(when #true (define x 1))",
            "(when (define x 1) 1)",
            "(while #false (define x 1))",
            "(while (define x 1) 1)",
            "(lambda () (define x 1))",
            "(let ((a (define x 1))) a)",
            "(let ((a 1)) (define x 1))",
            "(define x (define y 1))",
            "(set! x (define y 1))",
            "(+ (define x 1))",
            "((define x 1) 2)",
            "(begin (define x 1))",
            "(and (define x 1))",
            "(or (define x 1))",
        ] {
            let mut heap = Heap::default();
            let expr = Ast::parse_in(ModuleSource::USER, source, &mut heap).unwrap();
            let res = Compiler::for_module(ModuleSource::USER, &mut heap).compile(&expr);
            assert_eq!(res, Err(CompilerError::DefineNotAtTopLevel), "{source}");
        }

        // A failed nested define inside a top-level define should not leave a partial binding.
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            "(define outer (define inner 1))",
            &mut heap,
        )
        .unwrap();
        let res = Compiler::for_module(ModuleSource::USER, &mut heap).compile(&expr);
        assert_eq!(res, Err(CompilerError::DefineNotAtTopLevel));
        assert_eq!(
            heap.modules
                .source_to_id(&ModuleSource::USER)
                .and_then(|id| heap.modules.get(id))
                .unwrap()
                .get(symbol!("outer")),
            None
        );

        let begin_define = ast(AstKind::Begin(vec![ast(AstKind::Define {
            name: symbol!("x"),
            value: Box::new(ast(AstKind::Const(Val::int(1)))),
        })]));
        let res =
            Compiler::for_module(ModuleSource::USER, &mut Heap::default()).compile(&begin_define);
        assert_eq!(res, Err(CompilerError::DefineNotAtTopLevel));
    }

    #[test]
    fn file_module_compilation_emits_mark_loaded() {
        let mut heap = Heap::default();
        let file_mod = ModuleSource::file("lib/math.tl");
        let file_expr = Ast::parse_in(file_mod.clone(), "(if #true 1 2)", &mut heap).unwrap();
        let file_func = Compiler::for_module(file_mod.clone(), &mut heap)
            .compile_module(&file_expr)
            .unwrap();
        let file_handle = heap.modules.source_to_id(&file_mod).unwrap();
        assert_eq!(
            file_func.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::TRUE),
                Instruction::JumpIfNot(2),
                Instruction::PushConst(Val::int(1)),
                Instruction::Jump(1),
                Instruction::PushConst(Val::int(2)),
                Instruction::MarkLoaded(file_handle),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn internal_module_compilation_omits_mark_loaded() {
        let mut heap = Heap::default();
        let internal_expr = Ast::parse_in(ModuleSource::USER, "(if #true 1 2)", &mut heap).unwrap();
        let internal_func = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile_module(&internal_expr)
            .unwrap();
        assert!(
            !internal_func
                .instructions()
                .iter()
                .any(|instr| matches!(instr, Instruction::MarkLoaded(_)))
        );
    }

    #[test]
    fn tail_let_compiles_bindings_and_sets_locals_count() {
        let mut heap = Heap::default();
        let expr =
            Ast::parse_in(ModuleSource::USER, "(let ((x 1) (y 2)) (+ x y))", &mut heap).unwrap();
        let func = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let plus = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(func.locals_count(), 2);
        assert_eq!(
            func.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::int(1)),
                Instruction::SetLocal(0),
                Instruction::PushConst(Val::int(2)),
                Instruction::SetLocal(1),
                Instruction::Lookup(heap.modules.user_module(), plus),
                Instruction::LookupLocal(0),
                Instruction::LookupLocal(1),
                Instruction::Eval(2),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn non_tail_let_leaves_body_result_on_stack() {
        let mut heap = Heap::default();
        let non_tail =
            Ast::parse_in(ModuleSource::USER, "(+ 1 (let ((x 2)) x))", &mut heap).unwrap();
        let non_tail_func = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&non_tail)
            .unwrap();
        let plus = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(non_tail_func.locals_count(), 1);
        assert_eq!(
            non_tail_func.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), plus),
                Instruction::PushConst(Val::int(1)),
                Instruction::PushConst(Val::int(2)),
                Instruction::SetLocal(0),
                Instruction::LookupLocal(0),
                Instruction::Eval(2),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn empty_body_let_emits_nil_constant() {
        let mut heap = Heap::default();
        let empty_body = Ast::parse_in(ModuleSource::USER, "(let ((x 1)))", &mut heap).unwrap();
        let empty_body_func = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&empty_body)
            .unwrap();
        assert_eq!(empty_body_func.locals_count(), 1);
        assert_eq!(
            empty_body_func.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::int(1)),
                Instruction::SetLocal(0),
                Instruction::PushConst(Val::NIL),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn let_offsets_locals_after_parameters_and_handles_shadowing() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (a) (+ (let ((b 1) (a (+ a b))) a) a))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let [
            Instruction::PushConst(Val(ValRepr::BytecodeFunction(handle))),
            Instruction::Return,
        ] = bytecode.instructions().as_ref()
        else {
            panic!(
                "expected bytecode function, got {:?}",
                bytecode.instructions()
            );
        };
        let user_handle = heap.modules.source_to_id(&ModuleSource::USER).unwrap();
        let plus = heap
            .modules
            .get(user_handle)
            .unwrap()
            .slot(symbol!("+"))
            .unwrap();
        assert_eq!(
            heap.bytecode_functions.get(*handle).unwrap(),
            &BytecodeFunctionBuilder {
                parameters: vec![symbol!("a")],
                locals_count: 2,
                instructions: vec![
                    Instruction::Lookup(heap.modules.user_module(), plus),
                    Instruction::PushConst(Val::int(1)),
                    Instruction::SetLocal(1),
                    Instruction::Lookup(heap.modules.user_module(), plus),
                    Instruction::LookupLocal(0),
                    Instruction::LookupLocal(1),
                    Instruction::Eval(2),
                    Instruction::SetLocal(2),
                    Instruction::LookupLocal(2),
                    Instruction::LookupLocal(0),
                    Instruction::Eval(2),
                    Instruction::Return,
                ],
                ..BytecodeFunctionBuilder::new(user_handle)
            }
            .build()
        );
    }

    #[test]
    fn lambda_capturing_param_and_let_binding_identifies_local_captures() {
        let mut heap = Heap::default();
        let param_and_let = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (a) (let ((b 1)) (lambda () (+ a b))))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&param_and_let)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode, &heap),
            vec![(None, vec![UpvalueSource::Local(0), UpvalueSource::Local(1)])]
        );
    }

    #[test]
    fn lambda_capturing_shadowed_let_binding_captures_let_slot() {
        let mut heap = Heap::default();
        let shadowed = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (a) (let ((a 1)) (lambda () a)))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&shadowed)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode, &heap),
            vec![(None, vec![UpvalueSource::Local(1)])]
        );
    }

    #[test]
    fn lambda_capturing_top_level_let_binding_identifies_local_capture() {
        let mut heap = Heap::default();
        let top_level =
            Ast::parse_in(ModuleSource::USER, "(let ((x 1)) (lambda () x))", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&top_level)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode, &heap),
            vec![(None, vec![UpvalueSource::Local(0)])]
        );
    }

    #[test]
    fn set_on_module_symbol_emits_set_instruction() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(set! x 1)", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let x = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("x"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::int(1)),
                Instruction::Set(x),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn set_on_local_variable_emits_set_local_and_nil() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(set! b 1)", &mut heap).unwrap();
        let bytecode = Compiler::new(
            ModuleSource::USER,
            &mut heap,
            vec![symbol!("a"), symbol!("b")],
        )
        .compile(&expr)
        .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::int(1)),
                Instruction::SetLocal(1),
                Instruction::PushConst(Val::NIL),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn set_on_captured_variable_emits_set_upvalue_and_records_capture() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(
            ModuleSource::USER,
            "(lambda (x) (lambda () (set! x 2)))",
            &mut heap,
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let [
            Instruction::PushConst(Val(ValRepr::BytecodeFunction(outer_handle))),
            Instruction::Return,
        ] = bytecode.instructions().as_ref()
        else {
            panic!(
                "expected outer bytecode function: {:?}",
                bytecode.instructions()
            );
        };
        let outer = heap.bytecode_functions.get(*outer_handle).unwrap();
        let [Instruction::MakeClosure(inner_handle), Instruction::Return] =
            outer.instructions().as_ref()
        else {
            panic!(
                "expected MakeClosure in outer body: {:?}",
                outer.instructions()
            );
        };
        let inner = heap.bytecode_functions.get(*inner_handle).unwrap();
        assert_eq!(inner.captures(), &[UpvalueSource::Local(0)]);
        assert_eq!(
            inner.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::int(2)),
                Instruction::SetUpvalue(0),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn set_with_nested_import_returns_import_not_at_top_level_error() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(set! x (import vec))", &mut heap).unwrap();
        let res = Compiler::for_module(ModuleSource::USER, &mut heap).compile(&expr);
        assert_eq!(res, Err(CompilerError::ImportNotAtTopLevel));
    }

    #[test]
    fn when_without_body_in_tail_position_discards_pred_and_returns_nil() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(when 1)", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::int(1)),
                Instruction::PushConst(Val::NIL),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn when_without_body_in_non_tail_position_pops_pred_and_pushes_nil() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(f (when 1))", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let f = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("f"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), f),
                Instruction::PushConst(Val::int(1)),
                Instruction::Pop(1),
                Instruction::PushConst(Val::NIL),
                Instruction::Eval(1),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn tail_when_returns_from_body_and_nil_branch() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(when #true 1 2)", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::TRUE),
                Instruction::JumpIfNot(3),
                Instruction::PushConst(Val::int(1)),
                Instruction::PushConst(Val::int(2)),
                Instruction::Return,
                Instruction::PushConst(Val::NIL),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn non_tail_when_jumps_over_nil_branch_after_body() {
        let mut heap = Heap::default();
        let expr = Ast::parse_in(ModuleSource::USER, "(f (when #true 1 2))", &mut heap).unwrap();
        let bytecode = Compiler::for_module(ModuleSource::USER, &mut heap)
            .compile(&expr)
            .unwrap();
        let f = heap
            .modules
            .source_to_id(&ModuleSource::USER)
            .and_then(|id| heap.modules.get(id))
            .unwrap()
            .slot(symbol!("f"))
            .unwrap();
        assert_eq!(
            bytecode.instructions().as_ref(),
            &[
                Instruction::Lookup(heap.modules.user_module(), f),
                Instruction::PushConst(Val::TRUE),
                Instruction::JumpIfNot(4),
                Instruction::PushConst(Val::int(1)),
                Instruction::Pop(1),
                Instruction::PushConst(Val::int(2)),
                Instruction::Jump(1),
                Instruction::PushConst(Val::NIL),
                Instruction::Eval(1),
                Instruction::Return,
            ]
        );
    }
}
