;; Takolisp Standard Library Documentation Generator
;;
;; Generates a zero-JavaScript multi-page HTML reference site under `docs/`
;; (with `docs/index.html` as the entrypoint, `docs/styles.css` as a shared
;; stylesheet, and `docs/logo.svg` as the site logo/favicon) by introspecting
;; all loaded built-in modules via `meta` and writing the output via `fs`.
;;
;; Usage:
;;   cargo run -- --script tools/generate-docs.tl

(import fs)
(import "lib/util.tl")
(import "lib/metadata.tl")
(import "lib/render.tl")

(define styles-path "tools/styles.css")
(define logo-path "assets/logo.svg")
(define output-dir "docs")
(define modules-dir (str output-dir "/modules"))

(define (write-site)
  (let ((mods (metadata.stdlib-modules))
        (styles-css (fs.read styles-path))
        (logo-svg (fs.read logo-path)))
    (fs.mkdir modules-dir)
    (fs.write (str output-dir "/styles.css") styles-css)
    (fs.write (str output-dir "/logo.svg") logo-svg)
    (fs.write (str output-dir "/index.html") (render.render-index-page mods))
    (fs.write (str output-dir "/special-forms.html") (render.render-special-forms-page mods))
    (util.for-each
      (lambda (mod)
        (let ((path (str modules-dir "/" (str mod) ".html")))
          (fs.write path (render.render-module-page mod mods))))
      mods)
    (println "Wrote documentation to" (str output-dir "/index.html")
             (str "(" (+ 4 (len mods)) " files)"))))

(write-site)
