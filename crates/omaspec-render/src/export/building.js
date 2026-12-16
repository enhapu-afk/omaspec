// Code becomes a picture: the caret walks down the source and the diagram
// builds itself up, each line setting down what it draws. The timing is
// the one `omaspec play --build` draws its frames with: a box grows in, a
// line draws itself to its head, its words come after it. A click starts
// it again; with less motion asked for, the whole stands at once, and
// `#t=4` after the page's address holds it still 4 seconds in.
(() => {
  "use strict";
  const data = JSON.parse(document.getElementById("play").textContent);
  const svg = document.querySelector("#diagram > svg");
  const source = document.getElementById("source");
  const rows = [...source.querySelectorAll(".line")];
  const NS = "http://www.w3.org/2000/svg";
  const SMALL = 0.82;
  const clamp = (t) => Math.min(1, Math.max(0, t));
  const ease = (t) => {
    const s = clamp(t);
    return s * s * (3 - 2 * s);
  };
  const pace = data.pace || 1;

  // When the caret stands on a line, how far its boxes have grown, its
  // lines drawn and its words come.
  const lineAt = (t) => {
    let line = -1;
    data.starts.forEach((start, i) => {
      if (start <= t) line = i;
    });
    return line;
  };
  const grown = (line, t) => clamp(((t - data.starts[line]) * pace) / data.grow);
  const drawing = (line) =>
    data.starts[line] + (data.boxes[line] ? (data.grow * data.overlap) / pace : 0);
  const drawn = (line, t) => clamp(((t - drawing(line)) * pace) / data.draw);
  const worded = (line, t) =>
    clamp(((t - drawing(line) - data.draw / pace) * pace) / data.words);

  // Each part's groups, one a layer.
  const parts = data.parts.map((part) => {
    // A line's own groups go with the lines, which are drawn anew.
    const groups = [...svg.querySelectorAll(`g[class="${part.class}"]`)].filter((g) => !g.closest('[id="lines"]'));
    return { ...part, groups };
  });
  // A point of the picture's own units where `group` draws.
  const at = (group, [x, y]) => {
    const own = group.getCTM();
    const root = svg.getCTM();
    if (!own || !root) return [x, y];
    const point = svg.createSVGPoint();
    point.x = x;
    point.y = y;
    const inRoot = point.matrixTransform(root);
    const local = inRoot.matrixTransform(own.inverse());
    return [local.x, local.y];
  };

  // The first `share` of the line through `points`, by its length.
  const stretch = (points, share) => {
    const runs = points
      .slice(1)
      .map((p, i) => Math.hypot(p[0] - points[i][0], p[1] - points[i][1]));
    let left = runs.reduce((sum, run) => sum + run, 0) * clamp(share);
    const out = [points[0]];
    for (let i = 0; i < runs.length; i++) {
      const [a, b] = [points[i], points[i + 1]];
      if (runs[i] >= left) {
        const t = runs[i] > 0 ? left / runs[i] : 0;
        out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        return out;
      }
      left -= runs[i];
      out.push(b);
    }
    return out;
  };

  // The lines drawn anew, in the picture's own units, where its lines'
  // group stands; only where the picture is built by its parts.
  const linesGroup = svg.querySelector('[id="lines"]');
  let drawnLines = null;
  if (linesGroup && data.linesMatrix && data.parts.length > 0) {
    linesGroup.replaceChildren();
    drawnLines = document.createElementNS(NS, "g");
    drawnLines.setAttribute("transform", `matrix(${data.linesMatrix.join(" ")})`);
    linesGroup.appendChild(drawnLines);
  }
  const wires = data.wires.map((wire) => {
    if (!drawnLines || wire.points.length < 2) return null;
    const path = document.createElementNS(NS, "polyline");
    path.setAttribute("fill", "none");
    path.setAttribute("stroke", wire.color);
    path.setAttribute("stroke-width", wire.width);
    path.setAttribute("stroke-linejoin", "round");
    // Its own dashes: it is drawn as far as it has come, not dashed out.
    if (wire.dash) path.setAttribute("stroke-dasharray", wire.dash.join(" "));
    drawnLines.appendChild(path);
    const heads = wire.heads.map((head) => {
      const mark = document.createElementNS(NS, head.closed ? "polygon" : "polyline");
      mark.setAttribute("points", head.points.map((p) => p.join(",")).join(" "));
      mark.setAttribute("fill", head.fill);
      mark.setAttribute("stroke", head.color || wire.color);
      mark.setAttribute("stroke-width", Math.min(wire.width, 1.5));
      mark.setAttribute("stroke-linejoin", "round");
      drawnLines.appendChild(mark);
      return mark;
    });
    return { ...wire, path, heads };
  });

  // Without parts, the picture is uncovered top-down; for line charts
  // (`data.across`, REQ-204 / REQ-217), title and axes stay whole while only
  // `<g id="lines">` and data-series groups carry the horizontal reveal mask.
  let edge = null;
  if (parts.length === 0) {
    const [w, h] = data.size;
    const defs = document.createElementNS(NS, "defs");
    if (data.across) {
      defs.innerHTML =
        `<linearGradient id="build-fade" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="1" y2="0">` +
        `<stop offset="0" stop-color="white"/><stop offset="1" stop-color="white" stop-opacity="0"/></linearGradient>` +
        `<mask id="build-reveal" maskUnits="userSpaceOnUse" x="${-w}" y="${-h}" width="${w * 3}" height="${h * 3}">` +
        `<rect x="${-w}" y="${-h}" width="0" height="${h * 3}" fill="url(#build-fade)"/></mask>`;
      svg.appendChild(defs);
      const frameNames = new Set(["title", "header", "footer", "caption", "legend"]);
      const targets = [];
      if (linesGroup) targets.push(linesGroup);
      svg.querySelectorAll("g[class]").forEach((g) => {
        if (g.closest('[id="lines"]')) return;
        const cls = (g.getAttribute("class") || "").trim().split(/\s+/);
        const name = cls[0] === "part" ? cls[1] : cls[0];
        if (name && !name.startsWith("omaspec-") && !frameNames.has(name)) {
          targets.push(g);
        }
      });
      targets.forEach((g) => g.setAttribute("mask", "url(#build-reveal)"));
      edge = {
        gradient: defs.querySelector("linearGradient"),
        rect: defs.querySelector("rect"),
        ref: targets[0] || svg,
        x0: -w,
      };
    } else {
      defs.innerHTML =
        `<linearGradient id="build-fade" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="1">` +
        `<stop offset="0" stop-color="white"/><stop offset="1" stop-color="white" stop-opacity="0"/></linearGradient>` +
        `<mask id="build-reveal" maskUnits="userSpaceOnUse" x="0" y="0" width="${w}" height="${h}">` +
        `<rect width="${w}" height="0" fill="url(#build-fade)"/></mask>`;
      const holder = document.createElementNS(NS, "g");
      holder.setAttribute("mask", "url(#build-reveal)");
      while (svg.firstChild) holder.appendChild(svg.firstChild);
      svg.appendChild(defs);
      svg.appendChild(holder);
      edge = { gradient: defs.querySelector("linearGradient"), rect: defs.querySelector("rect") };
    }
  }
  const reached = (line) =>
    line < 0
      ? data.firstReach
      : data.reach.reduce((most, [at, y]) => (at <= line ? Math.max(most, y + 6) : most), data.firstReach);

  const draw = (t) => {
    const line = lineAt(t);
    // The caret on a line of comments, which is not shown, stays on the
    // line shown before it.
    let lit = line;
    while (lit >= 0 && rows[lit] && rows[lit].classList.contains("comment")) lit -= 1;
    rows.forEach((row, i) => {
      row.classList.toggle("ahead", line < 0 || i > line);
      row.classList.toggle("current", i === lit);
    });
    if (lit >= 0 && rows[lit]) {
      const top = rows[lit].offsetTop - source.clientHeight / 3;
      source.scrollTop = Math.max(0, top);
    }
    if (edge) {
      const to = reached(line);
      const from = reached(line - 1);
      const limit = data.across ? data.size[0] : data.size[1];
      const pos = t >= data.end ? limit + 40 : from + (to - from) * (line >= 0 ? ease(grown(line, t)) : 1);
      if (data.across) {
        const localPos = edge.ref ? at(edge.ref, [pos, 0])[0] : pos;
        const localStart = edge.ref ? at(edge.ref, [pos - 10, 0])[0] : pos - 10;
        edge.gradient.setAttribute("x1", localStart);
        edge.gradient.setAttribute("x2", localPos);
        edge.rect.setAttribute("width", Math.max(0, localPos - edge.x0));
      } else {
        edge.gradient.setAttribute("y1", pos - 10);
        edge.gradient.setAttribute("y2", pos);
        edge.rect.setAttribute("height", Math.max(0, pos));
      }
      return;
    }
    parts.forEach((part) => {
      let opacity;
      let scale = 1;
      if (line < part.line) {
        opacity = 0;
      } else if (part.words) {
        opacity = worded(part.line, t);
      } else {
        const g = ease(grown(part.line, t));
        opacity = g;
        scale = SMALL + (1 - SMALL) * g;
      }
      part.groups.forEach((group) => {
        group.setAttribute("opacity", opacity.toFixed(3));
        if (scale < 1) {
          const [x, y] = at(group.parentNode, part.middle);
          group.setAttribute("transform", `translate(${x} ${y}) scale(${scale}) translate(${-x} ${-y})`);
        } else {
          group.removeAttribute("transform");
        }
      });
    });
    wires.forEach((wire) => {
      if (!wire) return;
      const share = line < wire.line ? 0 : ease(drawn(wire.line, t));
      wire.path.setAttribute("points", stretch(wire.points, share).map((p) => p.join(",")).join(" "));
      wire.path.setAttribute("opacity", share > 0 ? 1 : 0);
      wire.heads.forEach((head) => head.setAttribute("opacity", share >= 1 ? 1 : 0));
    });
  };

  const length = data.end + data.hold;
  let begun = null;
  const tick = (time) => {
    if (begun === null) begun = time;
    const t = (time - begun) / 1000;
    draw(Math.min(t, data.end + 0.01));
    if (t < length) {
      requestAnimationFrame(tick);
    } else {
      begun = null;
      requestAnimationFrame(tick);
    }
  };
  // `#t=4`: the build as it stands 4 seconds in, still.
  const still = /(?:^#|&)t=([\d.]+)/.exec(location.hash);
  if (still) {
    draw(Number(still[1]));
  } else if (window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    draw(data.end + 1);
  } else {
    requestAnimationFrame(tick);
    document.getElementById("build").addEventListener("click", () => {
      begun = null;
    });
  }
})();
