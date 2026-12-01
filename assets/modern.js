/* =====================================================================
   CursorPie website: small behaviours of the modern layer (landing page)
   - the gallery rail: previous / next buttons that follow the scroll position
   Nothing here is needed to read the page: without it the rail still scrolls
   and swipes.
   ===================================================================== */
(function () {
    "use strict";

    /* gallery rail */
    var rail = document.querySelector("[data-rail]");
    if (rail) {
        var prev = document.querySelector("[data-rail-prev]");
        var next = document.querySelector("[data-rail-next]");
        var step = function () {
            var card = rail.querySelector(".mx-card");
            if (!card) return rail.clientWidth * 0.8;
            return card.getBoundingClientRect().width + 20;
        };
        var update = function () {
            var max = rail.scrollWidth - rail.clientWidth - 2;
            if (prev) prev.disabled = rail.scrollLeft <= 2;
            if (next) next.disabled = rail.scrollLeft >= max;
        };
        var go = function (dir) {
            var smooth = !window.matchMedia("(prefers-reduced-motion: reduce)")
                .matches;
            rail.scrollBy({
                left: dir * step(),
                behavior: smooth ? "smooth" : "auto",
            });
        };
        if (prev)
            prev.addEventListener("click", function () {
                go(-1);
            });
        if (next)
            next.addEventListener("click", function () {
                go(1);
            });
        rail.addEventListener("scroll", update, { passive: true });
        rail.addEventListener("keydown", function (e) {
            if (e.target !== rail) return;
            if (e.key === "ArrowRight") {
                e.preventDefault();
                go(1);
            }
            if (e.key === "ArrowLeft") {
                e.preventDefault();
                go(-1);
            }
        });
        if ("ResizeObserver" in window)
            new ResizeObserver(update).observe(rail);
        update();
    }
})();
