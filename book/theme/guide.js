"use strict";
// Puts each pair of pictures one over the other, with a slider to go between.
for (const figure of document.querySelectorAll(".compare")) {
    const pair = figure.querySelector(".pair");
    const slider = document.createElement("input");
    slider.type = "range";
    slider.min = 0;
    slider.max = 100;
    slider.value = 50;
    slider.setAttribute("aria-label", "How much to show without the feature");
    slider.addEventListener("input", () => pair.style.setProperty("--at", slider.value + "%"));
    pair.after(slider);
    figure.classList.add("slides");
}

// Where there are more than two, the slider has a stop for each.
for (const figure of document.querySelectorAll(".stops")) {
    const stack = figure.querySelector(".stack");
    const pictures = [...stack.children];
    const names = pictures.map((picture) => picture.querySelector("span").textContent);
    const slider = document.createElement("input");
    const stops = document.createElement("div");
    slider.type = "range";
    slider.min = 0;
    slider.max = pictures.length - 1;
    slider.setAttribute("aria-label", "What's on");
    stops.className = "names";
    const show = (at) => {
        slider.value = at;
        slider.setAttribute("aria-valuetext", names[at]);
        pictures.forEach((picture, i) => picture.classList.toggle("shown", i <= at));
        [...stops.children].forEach((stop, i) => stop.classList.toggle("shown", i === at));
    };
    names.forEach((name, i) => {
        const stop = document.createElement("button");
        stop.type = "button";
        stop.textContent = name;
        stop.addEventListener("click", () => show(i));
        stops.append(stop);
    });
    slider.addEventListener("input", () => show(Number(slider.value)));
    stack.after(slider, stops);
    figure.classList.add("slides");
    show(0);
}

// Films to compare play in step, and stop together.
for (const figure of document.querySelectorAll(".compare")) {
    const [film, other] = figure.querySelectorAll("video");
    if (!other) continue;
    const button = document.createElement("button");
    const label = () => (button.textContent = film.paused ? "Play" : "Pause");
    const play = (video) => video.play().catch(() => {}); // Some browsers won't unasked.
    button.type = "button";
    button.addEventListener("click", () => (film.paused ? play(film) : film.pause()));
    film.addEventListener("play", () => { label(); play(other); });
    film.addEventListener("pause", () => { label(); other.pause(); });
    film.addEventListener("timeupdate", () => {
        // How far the other is behind, whichever of them has started again.
        const lap = film.duration;
        const apart = film.currentTime - other.currentTime;
        const behind = apart - lap * Math.round(apart / lap);
        // It catches up by its speed, as a jump would show.
        if (Math.abs(behind) > 0.5) other.currentTime = film.currentTime;
        else other.playbackRate = 1 + behind;
    });
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
        film.autoplay = other.autoplay = false;
        film.pause();
        other.pause();
    }
    label();
    figure.append(button);
}

// Colours Rust by its naming conventions, which say what nearly every word is:
// mdBook's own highlighter leaves most types, calls and fields plain. Each group
// is a class in guide.css.
const RUST = new RegExp([
    /(?<comment>\/\/[^\n]*|\/\*[^]*?\*\/)/,
    /(?<string>\bb?r(?<hashes>#*)"[^]*?"\k<hashes>|\bb?"(?:\\[^]|[^"\\])*"|"(?:\\[^]|[^"\\])*"|'(?:\\u\{\w+\}|\\x\w\w|\\.|[^'\\])')/,
    /(?<lifetime>'[a-z_]\w*)/,
    /(?<attribute>#!?\[[^\]]*\])/,
    /(?<number>\b\d[\d_]*(?:x[\da-fA-F_]+)?(?:\.\d[\d_]*)?(?:e[+-]?\d+)?(?:_?[iuf](?:8|16|32|64|128|size))?\b)/,
    /(?<keyword>\b(?:as|async|await|break|const|continue|crate|dyn|else|enum|extern|false|fn|for|if|impl|in|let|loop|match|mod|move|mut|pub|ref|return|self|static|struct|super|trait|true|type|unsafe|use|where|while)\b)/,
    /(?<constant>\b[A-Z][A-Z\d_]+\b)/,
    /(?<type>\b(?:[A-Z]\w*|bool|char|str|[iu](?:8|16|32|64|128|size)|f32|f64)\b)/,
    /(?<macro>\b[a-z_]\w*!(?=\s*[([{]))/,
    /(?<function>\b[a-z_]\w*(?=\s*(?:::<[^()]*>)?\())/,
    /(?<field>\b[a-z_]\w*(?=\s*:(?!:))|(?<=[^.]\.)[a-z_]\w*)/,
].map((part) => part.source).join("|"), "g");

for (const code of document.querySelectorAll("pre > code.language-rust")) {
    // Code quoted from inside a function is indented as it is there. Take away
    // what every line has.
    const lines = code.textContent.split("\n");
    const indents = lines.filter((line) => line.trim()).map((line) => line.match(/^ */)[0].length);
    const text = lines.map((line) => line.slice(Math.min(...indents))).join("\n");
    const parts = [];
    let end = 0;
    for (const match of text.matchAll(RUST)) {
        const span = document.createElement("span");
        span.className = "rust-" + Object.keys(match.groups).find((name) => match.groups[name]);
        span.textContent = match[0];
        parts.push(text.slice(end, match.index), span);
        end = match.index + match[0].length;
    }
    code.replaceChildren(...parts, text.slice(end));
}
