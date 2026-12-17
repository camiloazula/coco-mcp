// The page reads in full without this script; it adds the filter, the
// theme switch, the copy buttons, the current item in the sidebar, the
// folding of the contents on a narrow screen, and the examples in print.
(function () {
  "use strict";
  var root = document.documentElement;
  var theme = document.getElementById("theme");
  var dark = function () {
    return root.dataset.theme
      ? root.dataset.theme === "dark"
      : matchMedia("(prefers-color-scheme: dark)").matches;
  };
  try {
    var saved = localStorage.getItem("mcp-docs-theme");
    if (saved === "dark" || saved === "light") root.dataset.theme = saved;
  } catch (e) {}
  theme.setAttribute("aria-pressed", String(dark()));
  theme.addEventListener("click", function () {
    root.dataset.theme = dark() ? "light" : "dark";
    theme.setAttribute("aria-pressed", String(dark()));
    try { localStorage.setItem("mcp-docs-theme", root.dataset.theme); } catch (e) {}
  });

  // The contents: folded on a narrow screen until asked for, always open on
  // a wide one, and folded again once a link in them is followed.
  var toc = document.querySelector(".toc");
  var narrow = matchMedia("(max-width: 860px)");
  var fold = function () { toc.open = !narrow.matches; };
  fold();
  if (narrow.addEventListener) narrow.addEventListener("change", fold);
  toc.addEventListener("click", function (e) {
    if (narrow.matches && e.target.closest("nav a")) toc.open = false;
  });

  var filter = document.getElementById("filter");
  var status = document.getElementById("filter-status");
  filter.addEventListener("input", function () {
    var words = filter.value.toLowerCase().split(/\s+/).filter(Boolean);
    var shown = 0;
    document.querySelectorAll("[data-search]").forEach(function (el) {
      var text = el.dataset.search;
      var on = words.every(function (w) { return text.indexOf(w) >= 0; });
      el.classList.toggle("hidden", !on);
      if (on && el.tagName === "ARTICLE") shown++;
    });
    document.querySelectorAll("[data-part]").forEach(function (part) {
      var left = part.querySelectorAll("li[data-search]:not(.hidden)").length;
      part.classList.toggle("hidden", words.length > 0 && !part.querySelector("[data-search]:not(.hidden)"));
      var count = part.querySelector(".count");
      if (count) count.textContent = words.length ? left : count.dataset.total;
    });
    document.getElementById("no-match").classList.toggle("hidden", shown > 0 || !words.length);
    status.textContent = !words.length ? ""
      : shown ? shown + (shown === 1 ? " item matches" : " items match")
      : "Nothing matches the filter";
    update();
  });
  document.addEventListener("keydown", function (e) {
    var active = document.activeElement;
    var typing = active && (/^(INPUT|TEXTAREA|SELECT)$/.test(active.tagName) || active.isContentEditable);
    if (e.key === "/" && !typing && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      filter.focus();
    } else if (e.key === "Escape" && active === filter) {
      filter.value = "";
      filter.dispatchEvent(new Event("input"));
      filter.blur();
    }
  });

  document.querySelectorAll(".copy").forEach(function (button) {
    var label = button.querySelector("span");
    button.addEventListener("click", function () {
      var text = button.parentElement.querySelector("pre").innerText;
      if (!navigator.clipboard) return;
      navigator.clipboard.writeText(text).then(function () {
        label.textContent = "Copied";
        setTimeout(function () { label.textContent = "Copy"; }, 1200);
      }, function () {});
    });
  });

  // Print every example, not only the open ones.
  var opened = [];
  addEventListener("beforeprint", function () {
    opened = [].filter.call(document.querySelectorAll("details.example:not([open])"), function (d) {
      d.open = true;
      return true;
    });
  });
  addEventListener("afterprint", function () {
    opened.forEach(function (d) { d.open = false; });
    opened = [];
  });

  // The current item: the last one whose top has passed the scroll padding,
  // or the one a link just went to while the page has not moved since.
  var links = {};
  document.querySelectorAll("nav a[href^='#']").forEach(function (a) {
    links[a.getAttribute("href").slice(1)] = a;
  });
  var targets = [].slice.call(document.querySelectorAll("#overview, article.item"));
  var side = document.querySelector(".side");
  var current = null, pin = null, ticking = false;
  function mark(link) {
    if (link === current) return;
    if (current) { current.classList.remove("current"); current.removeAttribute("aria-current"); }
    current = link;
    if (!link) return;
    link.classList.add("current");
    link.setAttribute("aria-current", "true");
    // Keep it in sight when the sidebar scrolls on its own.
    if (side.scrollHeight > side.clientHeight) {
      var l = link.getBoundingClientRect(), s = side.getBoundingClientRect();
      if (l.top < s.top + 48) side.scrollTop += l.top - s.top - 48;
      else if (l.bottom > s.bottom - 48) side.scrollTop += l.bottom - s.bottom + 48;
    }
  }
  function update() {
    ticking = false;
    if (pin && Math.abs(scrollY - pin.y) < 2) return mark(pin.link);
    pin = null;
    var edge = (parseFloat(getComputedStyle(root).scrollPaddingTop) || 0) + 1;
    var id = null;
    for (var i = 0; i < targets.length; i++) {
      var el = targets[i];
      if (!el.getClientRects().length) continue;
      var top = el.getBoundingClientRect().top;
      if (top <= edge || id === null) id = el.id;
      if (top > edge) break;
    }
    mark(links[id] || null);
  }
  function follow() {
    var link = links[location.hash.slice(1)];
    if (!link) return;
    pin = { link: link, y: scrollY };
    mark(link);
  }
  addEventListener("scroll", function () {
    if (!ticking) { ticking = true; requestAnimationFrame(update); }
  }, { passive: true });
  addEventListener("hashchange", follow);
  // A link to the item already in the address bar changes no hash.
  document.querySelector("nav").addEventListener("click", function (e) {
    var a = e.target.closest("a");
    if (a && a.getAttribute("href") === location.hash) setTimeout(follow);
  });
  addEventListener("load", follow);
  update();
})();
