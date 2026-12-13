use std::collections::HashMap;

use crate::{
    Module, ModuleId,
    ast::{Ast, AstKind},
    upvalue::UpvalueSource,
    val::{
        Shared, Symbol, Val,
        function::{BytecodeFunction, BytecodeFunctionBuilder, Instruction},
    },
};

/// A variable captured from an enclosing lexical scope by a lambda.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    pub name: Symbol,
    pub source: UpvalueSource,
}

#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum CompilerError {
    ModuleNotFound(ModuleId),
    ImportNotFound {
        module: ModuleId,
        alias: Symbol,
    },
    ImportNotAtTopLevel,
    ImportAliasConflict {
        alias: Symbol,
        existing: ModuleId,
        new: ModuleId,
    },
    NotImplemented(&'static str),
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
        if let Some(idx) = self.captures.iter().position(|c| c.source == source) {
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

    fn find_local(&self, name: &Symbol) -> Option<usize> {
        if let Some((_, local_idx)) = self.active_locals.iter().rfind(|(local, _)| local == name) {
            return Some(*local_idx);
        }
        if let Some(local_idx) = self.parameters.iter().rposition(|param| param == name) {
            return Some(local_idx);
        }
        None
    }

    fn into_bytecode(self, module: ModuleId, name: Option<Symbol>) -> BytecodeFunction {
        let captures = self
            .captures
            .into_iter()
            .map(|capture| capture.source)
            .collect();
        BytecodeFunctionBuilder {
            module,
            name,
            parameters: self.parameters,
            locals_count: self.locals_count,
            instructions: self.instructions,
            captures,
        }
        .build()
    }
}

pub struct Compiler<'a> {
    module: ModuleId,
    modules: &'a mut HashMap<ModuleId, Module>,
    scopes: Vec<FunctionScope>,
}

impl<'a> Compiler<'a> {
    pub fn new(
        module: ModuleId,
        modules: &'a mut HashMap<ModuleId, Module>,
        parameters: Vec<Symbol>,
    ) -> Compiler<'a> {
        modules
            .entry(module.clone())
            .or_insert_with(|| Module::new(module.clone()));
        Compiler {
            module,
            modules,
            scopes: vec![FunctionScope::new(parameters)],
        }
    }

    pub fn for_module(
        module: ModuleId,
        modules: &'a mut HashMap<ModuleId, Module>,
    ) -> Compiler<'a> {
        Self::new(module, modules, Vec::new())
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

    #[cfg(test)]
    fn into_instructions(mut self) -> Vec<Instruction> {
        self.scopes
            .pop()
            .expect("compiler always has at least one scope")
            .instructions
    }

    fn into_bytecode(mut self) -> BytecodeFunction {
        self.scopes
            .pop()
            .expect("compiler always has at least one scope")
            .into_bytecode(self.module, None)
    }

    fn compile_root(&mut self, ast: &Ast, tail_call: bool) -> Result<(), CompilerError> {
        self.prepare_module(ast, true)?;
        self.compile_one(ast, tail_call)?;
        Ok(())
    }

    pub fn compile(mut self, ast: &Ast) -> Result<BytecodeFunction, CompilerError> {
        self.compile_root(ast, true)?;
        Ok(self.into_bytecode())
    }

    #[cfg(test)]
    fn compile_to_instructions(mut self, ast: &Ast) -> Result<Vec<Instruction>, CompilerError> {
        self.compile_root(ast, true)?;
        Ok(self.into_instructions())
    }

    pub fn compile_module(mut self, ast: &Ast) -> Result<BytecodeFunction, CompilerError> {
        match &self.module {
            ModuleId::File(_) => {
                self.compile_root(ast, false)?;
                self.push(Instruction::MarkLoaded(self.module.clone()));
                self.push(Instruction::Return);
                Ok(self.into_bytecode())
            }
            ModuleId::Internal(_) => self.compile(ast),
        }
    }

    fn prepare_module(&mut self, ast: &Ast, is_top_level: bool) -> Result<(), CompilerError> {
        match &ast.kind {
            AstKind::Define { name, value } => {
                let current_module = self
                    .modules
                    .get_mut(&self.module)
                    .ok_or_else(|| CompilerError::ModuleNotFound(self.module.clone()))?;
                if current_module.get(name).is_none() {
                    current_module.insert(*name, Val::Undefined);
                }
                self.prepare_module(value, false)?;
            }
            AstKind::Import { module, alias } => {
                if !is_top_level {
                    return Err(CompilerError::ImportNotAtTopLevel);
                }
                let current_module = self
                    .modules
                    .get_mut(&self.module)
                    .ok_or_else(|| CompilerError::ModuleNotFound(self.module.clone()))?;
                match current_module.get_import(alias) {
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

    fn resolve_capture(&mut self, scope_idx: usize, ident: &Symbol) -> Option<usize> {
        let parent_idx = scope_idx.checked_sub(1)?;
        let scope = &self.scopes[parent_idx];
        let source = if let Some(local_idx) = scope.find_local(ident) {
            UpvalueSource::Local(local_idx)
        } else {
            let parent_capture_idx = self.resolve_capture(parent_idx, ident)?;
            UpvalueSource::Capture(parent_capture_idx)
        };
        Some(self.scopes[scope_idx].add_capture(*ident, source))
    }

    fn compile_one(&mut self, ast: &Ast, tail_call: bool) -> Result<(), CompilerError> {
        match &ast.kind {
            AstKind::Begin(exprs) | AstKind::TopLevel(exprs) => {
                return self.compile_begin(exprs.as_slice(), tail_call);
            }
            AstKind::And(exprs) => {
                self.compile_short_circuit(
                    exprs.as_slice(),
                    Val::Bool(true),
                    Instruction::JumpIfFalseOrPop,
                    tail_call,
                )?;
                return Ok(());
            }
            AstKind::Or(exprs) => {
                self.compile_short_circuit(
                    exprs.as_slice(),
                    Val::Bool(false),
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
            AstKind::Const(val) => self.compile_const(val.clone()),
            AstKind::Eval { func, args } => self.compile_eval(func, args.as_slice())?,
            AstKind::Define { name, value } => {
                self.compile_one(value, false)?;
                self.push(Instruction::Define(*name));
            }
            AstKind::Lookup { module_alias, name } => {
                self.compile_lookup(module_alias.as_ref(), name)?
            }
            AstKind::Lambda {
                name,
                parameters,
                body,
            } => self.compile_lambda(*name, parameters.clone(), body)?,
            AstKind::Let { bindings, body } => return self.compile_let(bindings, body, tail_call),
            AstKind::Import { module, .. } => {
                self.push(Instruction::EnsureLoaded(module.clone()));
                self.compile_const(Val::Nil);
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

    fn compile_lookup(
        &mut self,
        module_alias: Option<&Symbol>,
        ident: &Symbol,
    ) -> Result<(), CompilerError> {
        // 1. Lookup from module
        if let Some(alias) = module_alias {
            let current_module = self
                .modules
                .get(&self.module)
                .ok_or_else(|| CompilerError::ModuleNotFound(self.module.clone()))?;
            let target_module =
                current_module
                    .get_import(alias)
                    .ok_or_else(|| CompilerError::ImportNotFound {
                        module: self.module.clone(),
                        alias: *alias,
                    })?;
            self.push(Instruction::Lookup(target_module.clone(), *ident));
            return Ok(());
        }

        // 2. Local variables
        if let Some(idx) = self.current_scope().find_local(ident) {
            self.push(Instruction::LookupLocal(idx));
            return Ok(());
        }

        // 3. Enclosing lexical scope (closure capture)
        let scope_idx = self.scopes.len() - 1;
        if let Some(upvalue_idx) = self.resolve_capture(scope_idx, ident) {
            self.push(Instruction::LookupUpvalue(upvalue_idx));
            return Ok(());
        }

        // 4. Local module lookup
        let current_module = self
            .modules
            .get(&self.module)
            .ok_or_else(|| CompilerError::ModuleNotFound(self.module.clone()))?;
        let target_module = if current_module.get(ident).is_some() {
            self.module.clone()
        } else {
            ModuleId::GLOBAL
        };
        self.push(Instruction::Lookup(target_module, *ident));
        Ok(())
    }

    fn compile_const(&mut self, val: Val) {
        self.push(Instruction::PushConst(val));
    }

    fn compile_begin(&mut self, exprs: &[Ast], tail_call: bool) -> Result<(), CompilerError> {
        match exprs {
            [] => {
                self.push(Instruction::PushConst(Val::Nil));
                if tail_call {
                    self.push(Instruction::Return);
                }
            }
            [expr] => self.compile_one(expr, tail_call)?,
            [exprs @ .., final_expr] => {
                for expr in exprs {
                    self.compile_one(expr, false)?;
                }
                if !tail_call {
                    self.push(Instruction::Pop(exprs.len()));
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
            [exprs @ .., final_expr] => {
                let mut jump_indices = Vec::with_capacity(exprs.len());
                for expr in exprs {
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
        let then_jump_idx = self.push(Instruction::JumpIfNot(0));

        // Then branch
        self.compile_one(then_branch, tail_call)?;
        let end_jump_idx = self.current_scope().instructions.len();
        if !tail_call {
            self.push(Instruction::Jump(0));
        }
        let else_start = self.current_scope().instructions.len();

        // Else Branch
        let nil_else = Ast {
            kind: AstKind::Const(Val::Nil),
            span: (0..0).into(),
        };
        self.compile_one(else_branch.unwrap_or(&nil_else), tail_call)?;

        // Jump offsets are relative to the instruction after the jump.
        let end = self.current_scope().instructions.len();
        self.current_scope_mut().instructions[then_jump_idx] =
            Instruction::JumpIfNot(else_start - then_jump_idx - 1);
        if !tail_call {
            self.current_scope_mut().instructions[end_jump_idx] =
                Instruction::Jump(end - end_jump_idx - 1);
        }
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

        let bytecode_function = Shared::new(scope.into_bytecode(self.module.clone(), name));
        if bytecode_function.captures().is_empty() {
            self.compile_const(Val::BytecodeFunction(bytecode_function));
        } else {
            self.push(Instruction::MakeClosure(bytecode_function));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbol;
    use crate::val::SymbolTable;

    #[test]
    fn lookup_parameter_emits_lookup_local() {
        let ast = Ast::parse_in(ModuleId::USER, "b", &mut SymbolTable::new()).unwrap();
        let instructions = Compiler::new(
            ModuleId::USER,
            &mut HashMap::new(),
            vec![symbol!("a"), symbol!("b")],
        )
        .compile_to_instructions(&ast)
        .unwrap();
        assert_eq!(
            instructions,
            vec![Instruction::LookupLocal(1), Instruction::Return]
        );
    }

    #[test]
    fn lookup_non_parameter_emits_lookup_global() {
        let ast = Ast::parse_in(ModuleId::USER, "+", &mut SymbolTable::new()).unwrap();
        let instructions = Compiler::new(
            ModuleId::USER,
            &mut HashMap::new(),
            vec![symbol!("a"), symbol!("b")],
        )
        .compile_to_instructions(&ast)
        .unwrap();
        assert_eq!(
            instructions,
            vec![
                Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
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
        let expr = Ast::parse_in(ModuleId::USER, "a", &mut SymbolTable::new()).unwrap();
        let instructions = Compiler::new(
            ModuleId::USER,
            &mut HashMap::new(),
            vec![symbol!("a"), symbol!("b"), symbol!("a")],
        )
        .compile_to_instructions(&expr)
        .unwrap();
        assert_eq!(
            instructions,
            vec![Instruction::LookupLocal(2), Instruction::Return]
        );
    }

    #[test]
    fn constant_at_tail_emits_push_and_return() {
        let expr = Ast::parse_in(ModuleId::USER, "42", &mut SymbolTable::new()).unwrap();
        let instructions = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile_to_instructions(&expr)
            .unwrap();
        assert_eq!(
            instructions,
            vec![Instruction::PushConst(Val::Int(42)), Instruction::Return]
        );
    }

    #[test]
    fn empty_begin_emits_nil_constant() {
        let expr = Ast::parse_in(ModuleId::USER, "(begin)", &mut SymbolTable::new()).unwrap();
        let instructions = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile_to_instructions(&expr)
            .unwrap();
        assert_eq!(
            instructions,
            vec![Instruction::PushConst(Val::Nil), Instruction::Return]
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
                ast(AstKind::Const(Val::Int(1))),
                ast(AstKind::Const(Val::Int(2))),
                ast(AstKind::Const(Val::Int(3))),
            ]))],
        });
        let instructions = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile_to_instructions(&expr)
            .unwrap();
        assert_eq!(
            instructions,
            vec![
                Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
                Instruction::PushConst(Val::Int(1)),
                Instruction::PushConst(Val::Int(2)),
                Instruction::Pop(2),
                Instruction::PushConst(Val::Int(3)),
                Instruction::Eval(1),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn and_compiles_short_circuit_jumps() {
        let empty = Ast::parse_in(ModuleId::USER, "(and)", &mut SymbolTable::new()).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleId::USER, &mut HashMap::new())
                .compile_to_instructions(&empty)
                .unwrap(),
            vec![Instruction::PushConst(Val::Bool(true)), Instruction::Return]
        );

        let single = Ast::parse_in(ModuleId::USER, "(and 1)", &mut SymbolTable::new()).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleId::USER, &mut HashMap::new())
                .compile_to_instructions(&single)
                .unwrap(),
            vec![Instruction::PushConst(Val::Int(1)), Instruction::Return]
        );

        let tail = Ast::parse_in(ModuleId::USER, "(and 1 2 3)", &mut SymbolTable::new()).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleId::USER, &mut HashMap::new())
                .compile_to_instructions(&tail)
                .unwrap(),
            vec![
                Instruction::PushConst(Val::Int(1)),
                Instruction::JumpIfFalseOrPop(3),
                Instruction::PushConst(Val::Int(2)),
                Instruction::JumpIfFalseOrPop(1),
                Instruction::PushConst(Val::Int(3)),
                Instruction::Return,
            ]
        );

        let non_tail =
            Ast::parse_in(ModuleId::USER, "(+ (and 1 2))", &mut SymbolTable::new()).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleId::USER, &mut HashMap::new())
                .compile_to_instructions(&non_tail)
                .unwrap(),
            vec![
                Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
                Instruction::PushConst(Val::Int(1)),
                Instruction::JumpIfFalseOrPop(1),
                Instruction::PushConst(Val::Int(2)),
                Instruction::Eval(1),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn or_compiles_short_circuit_jumps() {
        let empty = Ast::parse_in(ModuleId::USER, "(or)", &mut SymbolTable::new()).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleId::USER, &mut HashMap::new())
                .compile_to_instructions(&empty)
                .unwrap(),
            vec![
                Instruction::PushConst(Val::Bool(false)),
                Instruction::Return
            ]
        );

        let single = Ast::parse_in(ModuleId::USER, "(or 1)", &mut SymbolTable::new()).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleId::USER, &mut HashMap::new())
                .compile_to_instructions(&single)
                .unwrap(),
            vec![Instruction::PushConst(Val::Int(1)), Instruction::Return]
        );

        let tail =
            Ast::parse_in(ModuleId::USER, "(or #false 2 3)", &mut SymbolTable::new()).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleId::USER, &mut HashMap::new())
                .compile_to_instructions(&tail)
                .unwrap(),
            vec![
                Instruction::PushConst(Val::Bool(false)),
                Instruction::JumpIfTrueOrPop(3),
                Instruction::PushConst(Val::Int(2)),
                Instruction::JumpIfTrueOrPop(1),
                Instruction::PushConst(Val::Int(3)),
                Instruction::Return,
            ]
        );

        let non_tail =
            Ast::parse_in(ModuleId::USER, "(+ (or #false 2))", &mut SymbolTable::new()).unwrap();
        assert_eq!(
            Compiler::for_module(ModuleId::USER, &mut HashMap::new())
                .compile_to_instructions(&non_tail)
                .unwrap(),
            vec![
                Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
                Instruction::PushConst(Val::Bool(false)),
                Instruction::JumpIfTrueOrPop(1),
                Instruction::PushConst(Val::Int(2)),
                Instruction::Eval(1),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn if_without_else_defaults_else_branch_to_nil() {
        let expr = Ast::parse_in(ModuleId::USER, "(if #true 1)", &mut SymbolTable::new()).unwrap();
        let instructions = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile_to_instructions(&expr)
            .unwrap();
        assert_eq!(
            instructions,
            vec![
                Instruction::PushConst(Val::Bool(true)),
                Instruction::JumpIfNot(2),
                Instruction::PushConst(Val::Int(1)),
                Instruction::Return,
                Instruction::PushConst(Val::Nil),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn tail_if_emits_return_in_both_branches_without_trailing_jump() {
        let expr =
            Ast::parse_in(ModuleId::USER, "(if #true 1 2)", &mut SymbolTable::new()).unwrap();
        let instructions = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile_to_instructions(&expr)
            .unwrap();
        assert_eq!(
            instructions,
            vec![
                Instruction::PushConst(Val::Bool(true)),
                Instruction::JumpIfNot(2),
                Instruction::PushConst(Val::Int(1)),
                Instruction::Return,
                Instruction::PushConst(Val::Int(2)),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn non_tail_if_jumps_over_else_branch_after_then() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(+ (if #true 1 2))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let instructions = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile_to_instructions(&expr)
            .unwrap();
        assert_eq!(
            instructions,
            vec![
                Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
                Instruction::PushConst(Val::Bool(true)),
                Instruction::JumpIfNot(2),
                Instruction::PushConst(Val::Int(1)),
                Instruction::Jump(1),
                Instruction::PushConst(Val::Int(2)),
                Instruction::Eval(1),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn call_emits_func_then_args_then_eval() {
        let expr = Ast::parse_in(ModuleId::USER, "(+ 1 2)", &mut SymbolTable::new()).unwrap();
        let instructions = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile_to_instructions(&expr)
            .unwrap();
        assert_eq!(
            instructions,
            vec![
                Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
                Instruction::PushConst(Val::Int(1)),
                Instruction::PushConst(Val::Int(2)),
                Instruction::Eval(2),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn lambda_compiles_body_with_its_own_parameters() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(lambda (x y) (+ x y))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let instructions = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile_to_instructions(&expr)
            .unwrap();
        assert_eq!(
            instructions,
            vec![
                Instruction::PushConst(Val::BytecodeFunction(
                    BytecodeFunctionBuilder {
                        parameters: vec![symbol!("x"), symbol!("y")],
                        instructions: vec![
                            Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
                            Instruction::LookupLocal(0),
                            Instruction::LookupLocal(1),
                            Instruction::Eval(2),
                            Instruction::Return,
                        ],
                        ..Default::default()
                    }
                    .build()
                    .into(),
                )),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn lambda_inherits_module_from_enclosing_compiler() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(lambda (x) (lambda (y) (+ z y)))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let module = ModuleId::file("examples/math.tl");
        let instructions = Compiler::for_module(module.clone(), &mut HashMap::new())
            .compile_to_instructions(&expr)
            .unwrap();
        assert_eq!(
            instructions,
            vec![
                Instruction::PushConst(Val::BytecodeFunction(
                    BytecodeFunctionBuilder {
                        module: module.clone(),
                        parameters: vec![symbol!("x")],
                        instructions: vec![
                            Instruction::PushConst(Val::BytecodeFunction(
                                BytecodeFunctionBuilder {
                                    module: module.clone(),
                                    parameters: vec![symbol!("y")],
                                    instructions: vec![
                                        Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
                                        Instruction::Lookup(ModuleId::GLOBAL, symbol!("z")),
                                        Instruction::LookupLocal(0),
                                        Instruction::Eval(2),
                                        Instruction::Return,
                                    ],
                                    ..Default::default()
                                }
                                .build()
                                .into(),
                            )),
                            Instruction::Return,
                        ],
                        ..Default::default()
                    }
                    .build()
                    .into(),
                )),
                Instruction::Return,
            ]
        );
    }

    fn collect_closures(bytecode: &BytecodeFunction) -> Vec<(Option<Symbol>, Vec<UpvalueSource>)> {
        let mut closures = Vec::new();
        for instr in bytecode.instructions().iter() {
            match instr {
                Instruction::PushConst(Val::BytecodeFunction(f)) => {
                    assert!(
                        f.captures().is_empty(),
                        "non-closure BytecodeFunction should not have captures"
                    );
                    closures.extend(collect_closures(f));
                }
                Instruction::MakeClosure(f) => {
                    closures.extend(collect_closures(f));
                    closures.push((f.name().cloned(), f.captures().to_vec()));
                }
                _ => {}
            }
        }
        closures
    }

    #[test]
    fn capturing_lambda_emits_make_closure_and_lookup_upvalue() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(lambda (x y) (lambda (z) (+ y x y z)))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&expr)
            .unwrap();
        let [
            Instruction::PushConst(Val::BytecodeFunction(outer)),
            Instruction::Return,
        ] = bytecode.instructions().as_ref()
        else {
            panic!(
                "expected outer bytecode function: {:?}",
                bytecode.instructions()
            );
        };
        let [Instruction::MakeClosure(inner), Instruction::Return] = outer.instructions().as_ref()
        else {
            panic!(
                "expected MakeClosure in outer body: {:?}",
                outer.instructions()
            );
        };
        assert_eq!(
            inner.captures(),
            &[UpvalueSource::Local(1), UpvalueSource::Local(0)]
        );
        assert_eq!(
            inner.instructions().as_ref(),
            &[
                Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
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
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(lambda (x) (lambda (y) (+ x y)))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode),
            vec![(None, vec![UpvalueSource::Local(0)])]
        );
    }

    #[test]
    fn lambda_capturing_multiple_parameters_records_indices_and_deduplicates() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(lambda (x y z) (lambda () (+ z x z)))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode),
            vec![(None, vec![UpvalueSource::Local(2), UpvalueSource::Local(0)])]
        );
    }

    #[test]
    fn nested_closures_propagate_captures_through_intermediate_lambdas() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(lambda (a) (lambda (b) (lambda (c) (+ a b c))))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode),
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
            let expr = Ast::parse_in(ModuleId::USER, source, &mut SymbolTable::new()).unwrap();
            let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
                .compile(&expr)
                .unwrap();
            assert_eq!(
                collect_closures(&bytecode),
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
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(lambda (a) (lambda () (lambda () (lambda () a))))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode),
            vec![
                (None, vec![UpvalueSource::Capture(0)]),
                (None, vec![UpvalueSource::Capture(0)]),
                (None, vec![UpvalueSource::Local(0)]),
            ]
        );
    }

    #[test]
    fn shadowed_parameter_is_not_captured_from_outer_lambda() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(lambda (x) (lambda (x) (+ x 1)))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&expr)
            .unwrap();
        assert!(
            collect_closures(&bytecode).is_empty(),
            "shadowed parameter should not produce a closure"
        );

        let three_level = Ast::parse_in(
            ModuleId::USER,
            "(lambda (x) (lambda (x) (lambda () x)))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&three_level)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode),
            vec![(None, vec![UpvalueSource::Local(0)])]
        );
    }

    #[test]
    fn duplicate_outer_parameter_captures_innermost_slot() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(lambda (x x) (lambda () x))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode),
            vec![(None, vec![UpvalueSource::Local(1)])]
        );
    }

    #[test]
    fn outer_parameter_shadows_module_global_for_capture() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(define x 10) (lambda (x) (lambda () x))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode),
            vec![(None, vec![UpvalueSource::Local(0)])]
        );
    }

    #[test]
    fn qualified_lookup_does_not_capture_same_named_outer_parameter() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            r#"(import "lib/math.tl" as x) (lambda (x) (lambda () x.y))"#,
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&expr)
            .unwrap();
        assert!(
            collect_closures(&bytecode).is_empty(),
            "qualified module lookup should not capture outer parameter"
        );
    }

    #[test]
    fn named_inner_lambda_and_sibling_closures_record_each_closure() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(define (outer x y) (define (get-x) x) (list get-x (lambda () y)))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode),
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
            "(lambda (x) (lambda () (define y x)))",
        ] {
            let expr = Ast::parse_in(ModuleId::USER, source, &mut SymbolTable::new()).unwrap();
            let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
                .compile(&expr)
                .unwrap();
            assert_eq!(
                collect_closures(&bytecode),
                vec![(None, vec![UpvalueSource::Local(0)])],
                "{source}"
            );
        }
    }

    #[test]
    fn file_module_with_closure_emits_make_closure() {
        let file_mod = ModuleId::file("lib/closure.tl");
        let expr = Ast::parse_in(
            file_mod.clone(),
            "(define (adder x) (lambda (y) (+ x y)))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(file_mod, &mut HashMap::new())
            .compile_module(&expr)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode),
            vec![(None, vec![UpvalueSource::Local(0)])]
        );
    }

    #[test]
    fn define_emits_define_instruction() {
        let expr = ast(AstKind::Define {
            name: symbol!("x"),
            value: Box::new(ast(AstKind::Const(Val::Int(1)))),
        });
        let instructions = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile_to_instructions(&expr)
            .unwrap();
        assert_eq!(
            instructions,
            vec![
                Instruction::PushConst(Val::Int(1)),
                Instruction::Define(symbol!("x")),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn compiler_creates_module_if_missing() {
        let mut symbols = SymbolTable::new();
        let existing = symbols.intern("existing");
        let mut modules = HashMap::new();
        let module_id = ModuleId::file("examples/new_mod.tl");
        assert!(!modules.contains_key(&module_id));

        Compiler::for_module(module_id.clone(), &mut modules);
        assert!(modules.contains_key(&module_id));

        modules
            .get_mut(&module_id)
            .unwrap()
            .insert(existing, Val::Int(7));
        Compiler::for_module(module_id.clone(), &mut modules);
        assert_eq!(
            modules.get(&module_id).unwrap().get(&existing),
            Some(&Val::Int(7))
        );
    }

    #[test]
    fn import_sets_alias_on_current_module_and_returns_nil() {
        let mut modules = HashMap::new();
        let current = ModuleId::internal(symbol!("user"));
        let expr = Ast::parse_in(
            current.clone(),
            r#"(import "path/to/file.tl" as f)"#,
            &mut SymbolTable::new(),
        )
        .unwrap();
        let instructions = Compiler::for_module(current.clone(), &mut modules)
            .compile_to_instructions(&expr)
            .unwrap();

        assert_eq!(
            modules.get(&current).unwrap().get_import(&symbol!("f")),
            Some(&ModuleId::file("path/to/file.tl"))
        );
        assert_eq!(
            instructions,
            vec![
                Instruction::EnsureLoaded(ModuleId::file("path/to/file.tl")),
                Instruction::PushConst(Val::Nil),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn import_returns_module_not_found_if_current_module_missing() {
        let mut modules = HashMap::new();
        let current = ModuleId::internal(symbol!("user"));
        let expr = Ast::parse_in(
            current.clone(),
            r#"(import "path/to/file.tl" as f)"#,
            &mut SymbolTable::new(),
        )
        .unwrap();
        let compiler = Compiler::for_module(current.clone(), &mut modules);
        compiler.modules.remove(&current);

        assert_eq!(
            compiler.compile_to_instructions(&expr),
            Err(CompilerError::ModuleNotFound(current))
        );
    }

    #[test]
    fn initial_pass_sets_undefined_defines_without_overwriting_existing() {
        let mut symbols = SymbolTable::new();
        let existing = symbols.intern("existing");
        let mut modules = HashMap::new();
        let current = ModuleId::USER;
        let mut user_mod = Module::new(current.clone());
        user_mod.insert(existing, Val::Int(99));
        modules.insert(current.clone(), user_mod);

        let expr = Ast::parse_in(
            current.clone(),
            "(define existing 1) (define fresh 2) (lambda () (define nested 3))",
            &mut symbols,
        )
        .unwrap();
        Compiler::for_module(current.clone(), &mut modules)
            .compile_to_instructions(&expr)
            .unwrap();

        let user_mod = modules.get(&current).unwrap();
        assert_eq!(user_mod.get(&existing), Some(&Val::Int(99)));
        assert_eq!(user_mod.get(&symbol!("fresh")), Some(&Val::Undefined));
        assert_eq!(user_mod.get(&symbol!("nested")), Some(&Val::Undefined));
    }

    #[test]
    fn lookup_uses_current_module_for_defined_symbols_including_forward_refs() {
        let mut modules = HashMap::new();
        let current = ModuleId::file("examples/app.tl");
        let expr = Ast::parse_in(
            current.clone(),
            "(define f (lambda () g)) (define g 42) g",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let instructions = Compiler::for_module(current.clone(), &mut modules)
            .compile_to_instructions(&expr)
            .unwrap();

        assert_eq!(instructions.last(), Some(&Instruction::Return));
        assert!(instructions.contains(&Instruction::Lookup(current.clone(), symbol!("g"))));
        let Val::BytecodeFunction(f) = (match &instructions[0] {
            Instruction::PushConst(val) => val,
            other => panic!("expected PushConst, got {other:?}"),
        }) else {
            panic!("expected BytecodeFunction");
        };
        assert_eq!(
            f.instructions().as_ref(),
            &[
                Instruction::Lookup(current, symbol!("g")),
                Instruction::Return
            ]
        );
    }

    #[test]
    fn lookup_resolves_module_alias_via_imports() {
        let mut modules = HashMap::new();
        let current = ModuleId::USER;
        let expr = Ast::parse_in(
            current.clone(),
            r#"(import "lib/math.tl" as m) m.add"#,
            &mut SymbolTable::new(),
        )
        .unwrap();
        let instructions = Compiler::for_module(current, &mut modules)
            .compile_to_instructions(&expr)
            .unwrap();

        assert_eq!(
            instructions,
            vec![
                Instruction::EnsureLoaded(ModuleId::file("lib/math.tl")),
                Instruction::PushConst(Val::Nil),
                Instruction::Lookup(ModuleId::file("lib/math.tl"), symbol!("add")),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn lookup_with_unknown_module_alias_returns_error() {
        let mut modules = HashMap::new();
        let current = ModuleId::USER;
        let expr = Ast::parse_in(current.clone(), "unknown.fn", &mut SymbolTable::new()).unwrap();
        let res =
            Compiler::for_module(current.clone(), &mut modules).compile_to_instructions(&expr);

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
        let mut modules = HashMap::new();
        let current = ModuleId::USER;
        let expr = Ast::parse_in(
            current.clone(),
            r#"(define f (lambda () m.add)) (import "lib/math.tl" as m)"#,
            &mut SymbolTable::new(),
        )
        .unwrap();
        let instructions = Compiler::for_module(current, &mut modules)
            .compile_to_instructions(&expr)
            .unwrap();

        let Val::BytecodeFunction(f) = (match &instructions[0] {
            Instruction::PushConst(val) => val,
            other => panic!("expected PushConst, got {other:?}"),
        }) else {
            panic!("expected BytecodeFunction");
        };
        assert_eq!(
            f.instructions().as_ref(),
            &[
                Instruction::Lookup(ModuleId::file("lib/math.tl"), symbol!("add")),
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
        ] {
            let mut modules = HashMap::new();
            let expr = Ast::parse_in(ModuleId::USER, source, &mut SymbolTable::new()).unwrap();
            let res =
                Compiler::for_module(ModuleId::USER, &mut modules).compile_to_instructions(&expr);
            assert_eq!(res, Err(CompilerError::ImportNotAtTopLevel), "{source}");
        }

        let begin_import = ast(AstKind::Begin(vec![ast(AstKind::Import {
            module: ModuleId::file("lib/math.tl"),
            alias: symbol!("math"),
        })]));
        let mut modules = HashMap::new();
        let res = Compiler::for_module(ModuleId::USER, &mut modules)
            .compile_to_instructions(&begin_import);
        assert_eq!(res, Err(CompilerError::ImportNotAtTopLevel));
    }

    #[test]
    fn compile_module_emits_mark_loaded_for_file_modules_only() {
        let file_mod = ModuleId::file("lib/math.tl");
        let file_expr =
            Ast::parse_in(file_mod.clone(), "(if #true 1 2)", &mut SymbolTable::new()).unwrap();
        let file_func = Compiler::for_module(file_mod.clone(), &mut HashMap::new())
            .compile_module(&file_expr)
            .unwrap();
        assert_eq!(
            file_func.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::Bool(true)),
                Instruction::JumpIfNot(2),
                Instruction::PushConst(Val::Int(1)),
                Instruction::Jump(1),
                Instruction::PushConst(Val::Int(2)),
                Instruction::MarkLoaded(file_mod),
                Instruction::Return,
            ]
        );

        let internal_expr =
            Ast::parse_in(ModuleId::USER, "(if #true 1 2)", &mut SymbolTable::new()).unwrap();
        let internal_func = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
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
    fn let_compiles_bindings_and_sets_locals_count() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(let ((x 1) (y 2)) (+ x y))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let func = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&expr)
            .unwrap();
        assert_eq!(func.locals_count(), 2);
        assert_eq!(
            func.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::Int(1)),
                Instruction::SetLocal(0),
                Instruction::PushConst(Val::Int(2)),
                Instruction::SetLocal(1),
                Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
                Instruction::LookupLocal(0),
                Instruction::LookupLocal(1),
                Instruction::Eval(2),
                Instruction::Return,
            ]
        );

        let non_tail = Ast::parse_in(
            ModuleId::USER,
            "(+ 1 (let ((x 2)) x))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let non_tail_func = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&non_tail)
            .unwrap();
        assert_eq!(non_tail_func.locals_count(), 1);
        assert_eq!(
            non_tail_func.instructions().as_ref(),
            &[
                Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
                Instruction::PushConst(Val::Int(1)),
                Instruction::PushConst(Val::Int(2)),
                Instruction::SetLocal(0),
                Instruction::LookupLocal(0),
                Instruction::Eval(2),
                Instruction::Return,
            ]
        );

        let empty_body =
            Ast::parse_in(ModuleId::USER, "(let ((x 1)))", &mut SymbolTable::new()).unwrap();
        let empty_body_func = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&empty_body)
            .unwrap();
        assert_eq!(empty_body_func.locals_count(), 1);
        assert_eq!(
            empty_body_func.instructions().as_ref(),
            &[
                Instruction::PushConst(Val::Int(1)),
                Instruction::SetLocal(0),
                Instruction::PushConst(Val::Nil),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn let_offsets_locals_after_parameters_and_handles_shadowing() {
        let expr = Ast::parse_in(
            ModuleId::USER,
            "(lambda (a) (+ (let ((b 1) (a (+ a b))) a) a))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let instructions = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile_to_instructions(&expr)
            .unwrap();
        assert_eq!(
            instructions,
            vec![
                Instruction::PushConst(Val::BytecodeFunction(
                    BytecodeFunctionBuilder {
                        parameters: vec![symbol!("a")],
                        locals_count: 2,
                        instructions: vec![
                            Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
                            Instruction::PushConst(Val::Int(1)),
                            Instruction::SetLocal(1),
                            Instruction::Lookup(ModuleId::GLOBAL, symbol!("+")),
                            Instruction::LookupLocal(0),
                            Instruction::LookupLocal(1),
                            Instruction::Eval(2),
                            Instruction::SetLocal(2),
                            Instruction::LookupLocal(2),
                            Instruction::LookupLocal(0),
                            Instruction::Eval(2),
                            Instruction::Return,
                        ],
                        ..Default::default()
                    }
                    .build()
                    .into(),
                )),
                Instruction::Return,
            ]
        );
    }

    #[test]
    fn lambda_capturing_let_binding_identifies_local_capture() {
        let param_and_let = Ast::parse_in(
            ModuleId::USER,
            "(lambda (a) (let ((b 1)) (lambda () (+ a b))))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&param_and_let)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode),
            vec![(None, vec![UpvalueSource::Local(0), UpvalueSource::Local(1)])]
        );

        let shadowed = Ast::parse_in(
            ModuleId::USER,
            "(lambda (a) (let ((a 1)) (lambda () a)))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&shadowed)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode),
            vec![(None, vec![UpvalueSource::Local(1)])]
        );

        let top_level = Ast::parse_in(
            ModuleId::USER,
            "(let ((x 1)) (lambda () x))",
            &mut SymbolTable::new(),
        )
        .unwrap();
        let bytecode = Compiler::for_module(ModuleId::USER, &mut HashMap::new())
            .compile(&top_level)
            .unwrap();
        assert_eq!(
            collect_closures(&bytecode),
            vec![(None, vec![UpvalueSource::Local(0)])]
        );
    }
}
