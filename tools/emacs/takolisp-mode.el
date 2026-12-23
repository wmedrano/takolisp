;;; takolisp-mode.el --- Major mode for Takolisp source files  -*- lexical-binding: t; -*-

;;; Commentary:

;; A major mode for editing Takolisp (`.tl') source files.
;;
;; The mode follows the language's tokenizer and reader:
;;
;; - `(' and `)' delimit lists, and `' is the quote prefix.
;; - Strings are double-quoted, with backslash escapes
;;   (\n \t \r \0 \b \f \\ \").
;; - `;' starts a line comment that runs to a newline or end of file.
;; - Atoms are runs of characters other than whitespace, `(', `)', `"',
;;   `;', and `''.  `#true' and `#false' are booleans, integers and
;;   floats are numeric literals, and all other atoms are symbols.
;;
;; The mode is enabled automatically for files with a `.tl' extension.

;;; Code:

(require 'lisp-mode)

(defgroup takolisp nil
  "Major mode for editing Takolisp source files."
  :group 'languages
  :prefix "takolisp-")

(defvar takolisp-mode-syntax-table
  (let ((table (make-syntax-table)))
    ;; Line comments: `;' to end of line.
    (modify-syntax-entry ?\; "<" table)
    (modify-syntax-entry ?\n ">" table)
    (modify-syntax-entry ?\r ">" table)
    ;; Double-quoted strings with backslash escapes.
    (modify-syntax-entry ?\" "\"" table)
    ;; Parenthesized lists.
    (modify-syntax-entry ?\( "()" table)
    (modify-syntax-entry ?\) ")(" table)
    ;; Quote prefix (`'x' and `'(a b)').
    (modify-syntax-entry ?\' "'" table)
    ;; The tokenizer treats every other non-whitespace character except
    ;; backslash (reserved for string escapes) as part of an atom, so
    ;; give those characters symbol syntax.  This keeps word/symbol
    ;; motion and font-lock boundaries consistent with the tokenizer.
    (dolist (char (string-to-list "_-+*/!?:.<>=&%$@^~|#[],{}`,"))
      (modify-syntax-entry char "_" table))
    table)
  "Syntax table for `takolisp-mode'.")

(defun takolisp--match-escape (limit)
  "Find the next string escape sequence before LIMIT.
Return non-nil if one was found.  Only match escapes inside strings,
where the escape syntax applies."
  (let ((found nil))
    (while (and (not found)
                (re-search-forward "\\\\\\(?:[ntr0bf\\\\\"]\\)" limit t))
      ;; `syntax-ppss' moves point to its POS argument and could clobber
      ;; match data, so preserve both.  Point returns to the match end
      ;; set by `re-search-forward', guaranteeing forward progress.
      (when (nth 3 (save-match-data
                     (save-excursion
                       (syntax-ppss (match-beginning 0)))))
        (setq found t)))
    found))

(defconst takolisp-font-lock-keywords
  `(;; Quote reader macro.
    ("'" (0 'font-lock-keyword-face))
    ;; Boolean literals.
    ("\\_<#\\(?:true\\|false\\)\\_>" (0 'font-lock-constant-face))
    ;; Integer and floating-point literals.
    (,(concat "\\_<[+-]?\\(?:[0-9]+\\(?:\\.[0-9]*\\)?\\|\\.[0-9]+\\)"
              "\\(?:[eE][+-]?[0-9]+\\)?\\_>")
     (0 'font-lock-number-face))
    ;; Valid escape sequences inside strings.
    (takolisp--match-escape (0 'font-lock-escape-face t))
    ;; Special forms.
    (,(concat "\\_<\\("
              (regexp-opt '("and" "as" "begin" "define" "if" "import"
                            "lambda" "let" "or" "quote" "set!" "when"
                            "while"))
              "\\)\\_>")
     (1 'font-lock-keyword-face))
    ;; Function definition: (define (name ...) ...)
    ("(\\s-*\\_<define\\_>\\s-+(\\s-*\\(\\(?:\\sw\\|\\s_\\)+\\)\\_>"
     (1 'font-lock-function-name-face))
    ;; Value definition: (define name ...)
    ("(\\s-*\\_<define\\_>\\s-+\\(\\(?:\\sw\\|\\s_\\)+\\)\\_>"
     (1 'font-lock-variable-name-face)))
  "Font-lock keywords for `takolisp-mode'.")

(defconst takolisp-imenu-generic-expression
  (list (list nil
              (concat "^[ \t]*(\\s-*\\_<define\\_>\\s-+(\\s-*"
                      "\\(\\(?:\\sw\\|\\s_\\)+\\)")
              1)
        (list "Variables"
              (concat "^[ \t]*(\\s-*\\_<define\\_>\\s-+"
                      "\\(\\(?:\\sw\\|\\s_\\)+\\)\\_>")
              1))
  "Imenu patterns for `takolisp-mode'.")

;; Indentation rules for Takolisp special forms, consulted by
;; `lisp-indent-line' through the `lisp-indent-function' symbol property.
(dolist (spec '((define . defun)
                (lambda . defun)
                (let . 1)
                (if . 2)
                (when . 1)
                (while . 1)
                (begin . 0)))
  (put (car spec) 'lisp-indent-function (cdr spec)))

;;;###autoload
(define-derived-mode takolisp-mode prog-mode "Takolisp"
  "Major mode for editing Takolisp source files.

\\{takolisp-mode-map}"
  :group 'takolisp
  (setq-local indent-line-function #'lisp-indent-line)
  (setq-local indent-region-function #'lisp-indent-region)
  (setq-local indent-tabs-mode nil)
  (setq-local parse-sexp-ignore-comments t)
  (setq-local comment-start ";")
  (setq-local comment-end "")
  (setq-local comment-start-skip ";+[ \t]*")
  (setq-local comment-add 1)
  (setq-local comment-use-syntax t)
  (setq-local font-lock-defaults '(takolisp-font-lock-keywords))
  (setq-local imenu-generic-expression takolisp-imenu-generic-expression)
  (setq-local add-log-current-defun-function #'lisp-current-defun-name)
  (electric-indent-local-mode 1))

;;;###autoload
(add-to-list 'auto-mode-alist '("\\.tl\\'" . takolisp-mode))

(provide 'takolisp-mode)
;;; takolisp-mode.el ends here
