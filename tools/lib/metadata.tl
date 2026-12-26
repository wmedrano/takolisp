;; Special-forms catalog and runtime module metadata introspection.

(import meta)
(import "util.tl")

;; Special forms (not exported as bindings in 'global)
(define special-forms
  (list
    (list "and"
          "(and expr ...)"
          "Evaluate expressions left to right, short-circuiting and returning the first #false value, or the last value (#true if no expressions are given).")
    (list "begin"
          "(begin expr ...)"
          "Evaluate expressions in sequence and return the value of the last expression, or nil if empty.")
    (list "define"
          "(define name expr) / (define (name param ...) body ...)"
          "Bind a variable or named function in the current module.")
    (list "if"
          "(if cond then [else])"
          "Evaluate cond; if truthy (anything other than #false), evaluate and return then, otherwise evaluate else (or return nil if omitted).")
    (list "import"
          "(import module [as alias]) / (import \"path.tl\" [as alias])"
          "Top-level only. Load a built-in or file module and bind it to an alias (defaulting to the module name or file stem) for qualified lookups such as alias.name.")
    (list "lambda"
          "(lambda (param ...) body ...)"
          "Create an anonymous closure capturing lexical bindings from enclosing scopes.")
    (list "let"
          "(let ((name expr) ...) body ...)"
          "Bind local variables sequentially (each initializer may reference earlier bindings) and evaluate body expressions in the new scope.")
    (list "or"
          "(or expr ...)"
          "Evaluate expressions left to right, short-circuiting and returning the first truthy value, or #false if all evaluate to #false (or if none are given).")
    (list "quote"
          "(quote datum) / 'datum"
          "Return datum unevaluated as a literal value (symbol, list, or constant).")
    (list "set!"
          "(set! name expr)"
          "Mutate an existing local, captured, or current-module binding to the value of expr. Always returns nil.")
    (list "when"
          "(when pred expr ...)"
          "Evaluate pred; if truthy (anything other than #false), evaluate expr ... in sequence and return the value of the last expression (or nil if none are given). Otherwise skip the body and return nil.")
    (list "while"
          "(while pred body ...)"
          "Repeatedly evaluate pred; while truthy (anything other than #false), evaluate body expressions in sequence. Always returns nil.")))

(define (stdlib-modules)
  (let ((mods (util.filter (lambda (m) (and (symbol? m) (!= m 'user)))
                           (meta.modules)))
        (globals (util.filter (lambda (m) (= m 'global)) mods))
        (others (util.filter (lambda (m) (!= m 'global)) mods)))
    (concat globals others)))

(define (module-summary mod)
  (if (= mod 'global)
      "Available everywhere without an import."
      (if (= mod 'fs)
          "UTF-8 file input, output, and directory creation. Load with (import fs)."
          (if (= mod 'map)
              "Map lookup and in-place mutation utilities. Load with (import map)."
              (if (= mod 'meta)
                  "Runtime module, binding, and docstring introspection. Load with (import meta)."
                  (if (= mod 'str)
                      "UTF-8 string manipulation utilities. Load with (import str)."
                      (if (= mod 'vec)
                          "In-place vector mutation utilities. Load with (import vec)."
                          (str "Built-in module. Load with (import " (str mod) ")."))))))))

(define (qualified-label mod name-str)
  (if (= mod 'global)
      (util.escape-html name-str)
      (str "<span class=\"mod-prefix\">" (util.escape-html (str mod)) ".</span>" (util.escape-html name-str))))
