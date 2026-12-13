'use strict';

/* global pele */

// Renders the Mermaid diagrams, `pre.mermaid` with the source as text, with
// Pele. This runs at the end of the page, before the print page is printed.
(function() {
    if (typeof pele === 'undefined' || typeof pele.mount !== 'function') {
        console.error('Pele is not loaded, the Mermaid diagrams are not rendered.');
        return;
    }
    document.querySelectorAll('pre.mermaid:not([data-pele-mounted])').forEach(function(el) {
        try {
            // Pele shows syntax errors in the element itself.
            pele.mount(el, el.textContent);
            // Until then, the source is shown as code.
            el.setAttribute('data-pele-mounted', '');
        } catch (e) {
            console.error('Pele could not render a Mermaid diagram:', e);
        }
    });
})();
