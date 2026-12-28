;; HTML page, section, entry, and navigation renderers for the Takolisp doc generator.

(import meta)
(import str)
(import "util.tl")
(import "metadata.tl")

(define repo-url "https://github.com/wmedrano/takolisp")

(define (render-entry id display-html signature desc)
  (let ((esc-id (util.escape-html id))
        (esc-sig (util.escape-html signature))
        (esc-desc (util.escape-html desc)))
    (str "<article class=\"entry\" id=\"" esc-id "\">\n"
         "  <div class=\"entry-head\">\n"
         "    <h2 class=\"entry-name\"><code>" display-html "</code></h2>\n"
         "    <a class=\"permalink\" href=\"#" esc-id "\" aria-label=\"Link to entry\">#</a>\n"
         "  </div>\n"
         "  <pre class=\"signature\"><code>" esc-sig "</code></pre>\n"
         (if (empty? desc)
             ""
             (str "  <p class=\"desc\">" esc-desc "</p>\n"))
         "</article>")))

(define (render-special-form-entry form)
  (let ((name (nth form 0))
        (sig (nth form 1))
        (desc (nth form 2))
        (id (str "sf-" (util.symbol-slug name))))
    (render-entry id (util.escape-html name) sig desc)))

(define (render-binding-entry mod sym)
  (let ((mod-str (str mod))
        (name-str (str sym))
        (doc (meta.docstring mod sym))
        (id (str "fn-" mod-str "-" (util.symbol-slug name-str)))
        (display-html (metadata.qualified-label mod name-str)))
    (if (empty? doc)
        (render-entry id display-html (str "(" name-str ")") "")
        (let ((lines (str.split doc "\n"))
              (sig (first lines))
              (desc (str.trim (str.join (rest lines) "\n"))))
          (render-entry id display-html sig desc)))))

(define (render-breadcrumb root-prefix current-label)
  (str "<nav class=\"breadcrumb\" aria-label=\"Breadcrumb\">\n"
       "  <a href=\"" root-prefix "index.html\">Overview</a>\n"
       "  <span aria-hidden=\"true\">/</span>\n"
       "  <span>" current-label "</span>\n"
       "</nav>\n"))

(define (render-special-forms-section)
  (str "<section class=\"doc-section\" id=\"special-forms\">\n"
       "  <div class=\"section-head\">\n"
       "    <h1><a href=\"#special-forms\">Special Forms</a></h1>\n"
       "  </div>\n"
       "  <p class=\"section-note\">Core syntax handled directly by the compiler rather than bound as functions in <code>global</code>.</p>\n"
       "  <div class=\"entries\">\n"
       (str.join (util.map render-special-form-entry metadata.special-forms) "\n")
       "\n  </div>\n"
       "</section>"))

(define (render-module-section mod)
  (let ((mod-str (str mod))
        (esc-mod (util.escape-html mod-str))
        (sec-id (str "mod-" esc-mod))
        (bindings (meta.bindings mod))
        (import-badge (if (= mod 'global)
                          ""
                          (str "    <code class=\"import-pill\">(import " esc-mod ")</code>\n"))))
    (str "<section class=\"doc-section\" id=\"" sec-id "\">\n"
         "  <div class=\"section-head\">\n"
         "    <h1><a href=\"#" sec-id "\">Module <code>" esc-mod "</code></a></h1>\n"
         "  </div>\n"
         "  <div class=\"section-meta\">\n"
         "    <p class=\"section-note\">" (util.escape-html (metadata.module-summary mod)) "</p>\n"
         import-badge
         "  </div>\n"
         "  <div class=\"entries\">\n"
         (str.join (util.map (lambda (sym) (render-binding-entry mod sym)) bindings) "\n")
         "\n  </div>\n"
         "</section>")))

(define (render-nav-link href label is-active)
  (let ((link-class (if is-active " class=\"nav-link active\" aria-current=\"page\"" " class=\"nav-link\"")))
    (str "        <a href=\"" href "\"" link-class ">" label "</a>")))

(define (render-sidebar-special-forms root-prefix active-key)
  (render-nav-link (str root-prefix "special-forms.html")
                   "Special Forms"
                   (= active-key "special-forms")))

(define (render-sidebar-module mod root-prefix active-key)
  (let ((mod-str (str mod))
        (esc-mod (util.escape-html mod-str)))
    (render-nav-link (str root-prefix "modules/" esc-mod ".html")
                     esc-mod
                     (= active-key (str "mod-" mod-str)))))

(define (render-module-card mod)
  (let ((esc-mod (util.escape-html (str mod)))
        (import-meta (if (= mod 'global)
                         ""
                         (str "  <div class=\"overview-card-meta\"><code class=\"import-pill\">(import " esc-mod ")</code></div>\n"))))
    (str "<a class=\"overview-card\" href=\"modules/" esc-mod ".html\">\n"
         "  <span class=\"overview-card-title\"><code>" esc-mod "</code></span>\n"
         "  <p class=\"overview-card-desc\">" (util.escape-html (metadata.module-summary mod)) "</p>\n"
         import-meta
         "</a>")))

(define (render-page title root-prefix active-key mods body-html)
  (let ((sidebar-html (str (render-nav-link (str root-prefix "index.html")
                                            "Overview"
                                            (= active-key "index"))
                           "\n"
                           (render-sidebar-special-forms root-prefix active-key)
                           "\n"
                           (str.join
                             (util.map
                               (lambda (mod) (render-sidebar-module mod root-prefix active-key))
                               mods)
                             "\n"))))
    (str "<!DOCTYPE html>\n"
         "<html lang=\"en\">\n"
         "<head>\n"
         "  <meta charset=\"utf-8\">\n"
         "  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n"
         "  <title>" (util.escape-html title) "</title>\n"
         "  <link rel=\"icon\" type=\"image/svg+xml\" href=\"" root-prefix "logo.svg\">\n"
         "  <link rel=\"preconnect\" href=\"https://fonts.googleapis.com\">\n"
         "  <link rel=\"preconnect\" href=\"https://fonts.gstatic.com\" crossorigin>\n"
         "  <link rel=\"stylesheet\" href=\"https://fonts.googleapis.com/css2?family=Fira+Code:wght@400..700&amp;family=Fira+Sans:ital,wght@0,400;0,500;0,600;0,700;1,400&amp;display=swap\">\n"
         "  <link rel=\"stylesheet\" href=\"" root-prefix "styles.css\">\n"
         "</head>\n"
         "<body>\n"
         "  <div class=\"layout\">\n"
         "    <aside class=\"sidebar\" aria-label=\"Table of contents\">\n"
         "      <a class=\"brand\" href=\"" root-prefix "index.html\">\n"
         "        <img class=\"brand-logo\" src=\"" root-prefix "logo.svg\" alt=\"\" width=\"42\" height=\"42\">\n"
         "        <span class=\"brand-text\">\n"
         "          <span class=\"brand-title\">Takolisp</span>\n"
         "          <span class=\"brand-sub\">Standard Library Reference</span>\n"
         "        </span>\n"
         "      </a>\n"
         "      <nav>\n"
         sidebar-html
         "\n      </nav>\n"
         "      <div class=\"sidebar-footer\">\n"
         "        <a class=\"nav-link external-link\" href=\"" repo-url "\">\n"
         "          <svg class=\"nav-icon\" viewBox=\"0 0 16 16\" width=\"16\" height=\"16\" fill=\"currentColor\" aria-hidden=\"true\"><path d=\"M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27s1.36.09 2 .27c1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.01 8.01 0 0 0 16 8c0-4.42-3.58-8-8-8Z\"/></svg>\n"
         "          <span>GitHub</span>\n"
         "          <span class=\"external-arrow\" aria-hidden=\"true\">&#8599;</span>\n"
         "        </a>\n"
         "      </div>\n"
         "    </aside>\n"
         "    <main class=\"content\" id=\"top\">\n"
         body-html
         "\n      <footer class=\"page-footer\">\n"
         "        Generated with <a href=\"" repo-url "/blob/main/tools/generate-docs.tl\">Takolisp</a>.\n"
         "      </footer>\n"
         "    </main>\n"
         "  </div>\n"
         "</body>\n"
         "</html>\n")))

(define (render-index-page mods)
  (let ((body-html
          (str "      <header class=\"page-header\">\n"
               "        <img class=\"hero-logo\" src=\"logo.svg\" alt=\"Takolisp logo\" width=\"96\" height=\"96\">\n"
               "        <div class=\"hero-text\">\n"
               "          <h1>Takolisp Standard Library</h1>\n"
               "        </div>\n"
               "      </header>\n"
               "      <section class=\"overview-section\">\n"
               "        <h2 class=\"overview-heading\">Core Language</h2>\n"
               "        <div class=\"overview-grid\">\n"
               "          <a class=\"overview-card\" href=\"special-forms.html\">\n"
               "            <span class=\"overview-card-title\">Special Forms</span>\n"
               "            <p class=\"overview-card-desc\">Core syntax handled directly by the compiler rather than bound as functions in <code>global</code>.</p>\n"
               "          </a>\n"
               "        </div>\n"
               "      </section>\n"
               "      <section class=\"overview-section\">\n"
               "        <h2 class=\"overview-heading\">Built-in Modules</h2>\n"
               "        <div class=\"overview-grid\">\n"
               (str.join (util.map render-module-card mods) "\n")
               "\n        </div>\n"
               "      </section>")))
    (render-page "Takolisp Standard Library Reference" "" "index" mods body-html)))

(define (render-special-forms-page mods)
  (let ((body-html (str (render-breadcrumb "" "Special Forms")
                        (render-special-forms-section))))
    (render-page "Special Forms - Takolisp Standard Library" "" "special-forms" mods body-html)))

(define (render-module-page mod mods)
  (let ((mod-str (str mod))
        (esc-mod (util.escape-html mod-str))
        (body-html (str (render-breadcrumb "../" (str "Module <code>" esc-mod "</code>"))
                        (render-module-section mod))))
    (render-page (str "Module " mod-str " - Takolisp Standard Library")
                 "../"
                 (str "mod-" mod-str)
                 mods
                 body-html)))
