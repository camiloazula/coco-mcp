// The page reads in full without this script; it adds the filter, the
// theme switch, the copy buttons and the current item in the sidebar.
(function () {
  "use strict";
  var root = document.documentElement;
  try {
    var saved = localStorage.getItem("mcp-docs-theme");
    if (saved === "dark" || saved === "light") root.dataset.theme = saved;
  } catch (e) {}

  document.getElementById("theme").addEventListener("click", function () {
    var dark = root.dataset.theme
      ? root.dataset.theme === "dark"
      : matchMedia("(prefers-color-scheme: dark)").matches;
    root.dataset.theme = dark ? "light" : "dark";
    try { localStorage.setItem("mcp-docs-theme", root.dataset.theme); } catch (e) {}
  });

  var filter = document.getElementById("filter");
  filter.addEventListener("input", function () {
    var words = filter.value.toLowerCase().split(/\s+/).filter(Boolean);
    var matches = function (el) {
      var text = el.dataset.search || "";
      return words.every(function (w) { return text.indexOf(w) >= 0; });
    };
    var any = false;
    document.querySelectorAll("[data-search]").forEach(function (el) {
      var shown = matches(el);
      el.classList.toggle("hidden", !shown);
      if (shown && el.tagName === "ARTICLE") any = true;
    });
    document.querySelectorAll("[data-part]").forEach(function (part) {
      part.classList.toggle("hidden", !part.querySelector("[data-search]:not(.hidden)"));
    });
    document.querySelectorAll(".unfiltered").forEach(function (el) {
      el.classList.toggle("hidden", words.length > 0);
    });
    document.getElementById("no-match").classList.toggle("hidden", any || !words.length);
  });
  document.addEventListener("keydown", function (e) {
    if (e.key === "/" && document.activeElement !== filter) {
      e.preventDefault();
      filter.focus();
    } else if (e.key === "Escape" && document.activeElement === filter) {
      filter.value = "";
      filter.dispatchEvent(new Event("input"));
      filter.blur();
    }
  });

  document.querySelectorAll(".copy").forEach(function (button) {
    button.addEventListener("click", function () {
      var text = button.parentElement.querySelector("pre").innerText;
      var done = function () {
        button.textContent = "Copied";
        setTimeout(function () { button.textContent = "Copy"; }, 1200);
      };
      if (navigator.clipboard) navigator.clipboard.writeText(text).then(done, function () {});
    });
  });

  var links = {};
  document.querySelectorAll("nav li a").forEach(function (a) {
    links[decodeURIComponent(a.getAttribute("href").slice(1))] = a;
  });
  if ("IntersectionObserver" in window) {
    var current = null;
    var observer = new IntersectionObserver(function (entries) {
      entries.forEach(function (entry) {
        if (!entry.isIntersecting) return;
        var link = links[entry.target.id];
        if (!link) return;
        if (current) current.classList.remove("current");
        current = link;
        link.classList.add("current");
      });
    }, { rootMargin: "0px 0px -70% 0px" });
    document.querySelectorAll("article.item").forEach(function (el) { observer.observe(el); });
  }
})();
