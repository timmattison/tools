use crate::Recording;
use anyhow::{Context, Result};
use base64::{engine::general_purpose, Engine as _};
use minijinja::{context, Environment};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use termstate::TerminalTheme;

const HTML_TEMPLATE: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>{{ title }}</title>
    <!-- xterm.js -->
    <link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/xterm@5.3.0/css/xterm.css" />
    <script src="https://cdn.jsdelivr.net/npm/xterm@5.3.0/lib/xterm.js"></script>
    <script src="https://cdn.jsdelivr.net/npm/xterm-addon-fit@0.8.0/lib/xterm-addon-fit.js"></script>
    <!-- pako for decompression if needed -->
    <script src="https://cdn.jsdelivr.net/npm/pako@2.1.0/dist/pako.min.js"></script>
    <style>
        body {
            margin: 0;
            padding: 20px;
            background-color: #1e1e1e;
            color: #ffffff;
            font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
        }
        .container {
            max-width: 1200px;
            margin: 0 auto;
        }
        .header {
            text-align: center;
            margin-bottom: 20px;
        }
        .terminal-container {
            background-color: {{ theme.background }};
            border-radius: 8px;
            padding: 20px;
            box-shadow: 0 4px 8px rgba(0, 0, 0, 0.3);
            position: relative;
        }
        #terminal {
            width: 100%;
            height: 600px;
        }
        .controls {
            margin-top: 20px;
            text-align: center;
        }
        .controls button {
            background-color: #4a4a4a;
            color: white;
            border: none;
            padding: 10px 20px;
            margin: 0 5px;
            border-radius: 5px;
            cursor: pointer;
            font-family: inherit;
        }
        .controls button:hover {
            background-color: #5a5a5a;
        }
        .controls button:disabled {
            background-color: #2a2a2a;
            cursor: not-allowed;
        }
        .progress-bar {
            width: 100%;
            height: 4px;
            background-color: #333;
            border-radius: 2px;
            margin: 10px 0;
            position: relative;
            overflow: visible;
        }
        .progress-fill {
            height: 100%;
            border-radius: 2px;
            background-color: #007acc;
            width: 0%;
            transition: width 0.1s ease;
        }
        .chapter-marker {
            position: absolute;
            top: -4px;
            width: 4px;
            height: 12px;
            margin-left: -2px;
            padding: 0;
            border: none;
            border-radius: 1px;
            background-color: #f9e2af;
            cursor: pointer;
        }
        .chapter-marker:hover, .chapter-marker:focus-visible {
            background-color: #ffffff;
        }
        .time-display {
            text-align: center;
            margin: 10px 0;
            font-size: 12px;
            color: #888;
        }
        .speed-control {
            margin: 10px 0;
            text-align: center;
        }
        .speed-control select {
            background-color: #4a4a4a;
            color: white;
            border: 1px solid #666;
            padding: 5px 10px;
            border-radius: 3px;
            font-family: inherit;
        }
        {%- if fixed_grid %}
        /* The box of the terminal gets the height of the recording. */
        #terminal {
            position: relative;
            height: auto;
            {%- if zooms %}
            transform-origin: 0 0;
            {%- endif %}
        }
        {%- endif %}
        {%- if annotations %}
        .annotation-band {
            position: relative;
            z-index: 4;
            display: grid;
            justify-items: center;
            margin: 8px 0;
            pointer-events: none;
        }
        .annotation-band > .annotation {
            grid-area: 1 / 1;
        }
        .highlight-overlay,
        .annotation-overlay {
            position: absolute;
            inset: 0;
            pointer-events: none;
        }
        /* From the bottom: the highlights, the texts of the bands (4), and the
           texts over the terminal. */
        .highlight-overlay {
            z-index: 3;
        }
        .annotation-overlay {
            z-index: 5;
        }
        .annotation-overlay > .annotation {
            position: absolute;
        }
        .annotation {
            padding: 0.2em 0.6em;
            line-height: 1.3;
            white-space: pre-wrap;
            visibility: hidden;
            opacity: 0;
        }
        .highlight {
            position: absolute;
            box-sizing: border-box;
            visibility: hidden;
            opacity: 0;
        }
        .highlight-box {
            border-radius: 3px;
        }
        /* An arrow that points right. It turns around its tip. */
        .highlight-arrow {
            clip-path: polygon(0 35%, 60% 35%, 60% 0, 100% 50%, 60% 100%, 60% 65%, 0 65%);
            transform-origin: 100% 50%;
        }
        {%- endif %}
        {%- if zooms %}
        /* The dim of the zooms is under the highlights. */
        .zoom-overlay {
            position: absolute;
            inset: 0;
            z-index: 2;
            overflow: hidden;
            pointer-events: none;
        }
        /* The blend adds the opacities of the dims. */
        .zoom-dim {
            position: absolute;
            visibility: hidden;
            opacity: 0;
            mix-blend-mode: plus-lighter;
        }
        {%- endif %}
    </style>
</head>
<body>
    <div class="container">
        <div class="header">
            <h1>{{ title }}</h1>
            <p>Duration: {{ duration }}s | {{ events_count }} events</p>
        </div>
        
        <div class="terminal-container">
            <div id="terminal"></div>
            
            <div class="progress-bar">
                <div class="progress-fill" id="progress"></div>
                <div id="chapter-markers"></div>
            </div>
            
            <div class="time-display">
                <span id="current-time">0:00</span> / <span id="total-time">{{ duration_formatted }}</span>
            </div>
            
            <div class="controls">
                <button id="play-pause">▶️ Play</button>
                <button id="restart">⏮️ Restart</button>
                <button id="step-back">⏪ -5s</button>
                <button id="step-forward">⏩ +5s</button>
            </div>
            
            <div class="speed-control">
                Speed: 
                <select id="speed">
                    <option value="0.25">0.25x</option>
                    <option value="0.5">0.5x</option>
                    <option value="1" selected>1x</option>
                    <option value="1.5">1.5x</option>
                    <option value="2">2x</option>
                    <option value="3">3x</option>
                </select>
            </div>
        </div>
    </div>

    <script>
        function formatTime(seconds) {
            const minutes = Math.floor(seconds / 60);
            const rest = Math.floor(seconds % 60);
            return `${minutes}:${rest.toString().padStart(2, '0')}`;
        }

        {%- if fixed_grid %}

        // Tells if `item` shows for a time: it does not start before 0, and it
        // lasts more than 0 s.
        function showsForATime({ start, duration }) {
            return Number.isFinite(start) && start >= 0 && Number.isFinite(duration) && duration > 0;
        }

        // How much of an item shows at `time`: 0 outside its time, 1 inside it,
        // and a ramp of `seconds` at each end. Each ramp lasts at most half the
        // duration, thus each item gets to 1.
        function rampAt({ start, duration }, seconds, time) {
            const end = start + duration;
            if (!(time >= start && time < end)) return 0;
            const length = Math.min(seconds, duration / 2);
            if (!(length > 0)) return 1;
            return Math.min(1, (time - start) / length, (end - time) / length);
        }

        // A number inside [low, high]. A value that is not a finite number gives `fallback`.
        function clampNumber(value, low, high, fallback) {
            if (typeof value !== 'number' || !Number.isFinite(value)) return fallback;
            return Math.min(high, Math.max(low, value));
        }

        // The step of the font size of a recording that is wider than the page.
        const FONT_STEP = 0.5;
        // The color over each row outside a row range, and over each cell outside
        // the region of a zoom.
        const DIM_COLOR = 'rgba(0, 0, 0, 0.6)';

        // The size of the screen of `terminal` in cells, and in pixels with no zoom.
        function screenGrid(terminal) {
            const screen = terminal.element ? terminal.element.querySelector('.xterm-screen') : null;
            const { rows, cols: columns } = terminal;
            const width = screen ? screen.offsetWidth : 0;
            const height = screen ? screen.offsetHeight : 0;
            return {
                rows,
                columns,
                width,
                height,
                cellWidth: columns > 0 ? width / columns : 0,
                cellHeight: rows > 0 ? height / rows : 0,
            };
        }

        // The cells of `region` on a screen of `rows` by `columns` cells. The end
        // row and the end column are not in the region. A row or a column outside
        // the screen becomes the last one, and a region that ends before its start
        // gets its first cell.
        function regionCells(region, { rows, columns }) {
            const rowOf = (row) => clampNumber(row, 0, Math.max(0, rows - 1), 0);
            const columnOf = (column) => clampNumber(column, 0, Math.max(0, columns - 1), 0);
            const firstRow = rowOf(region.first_row);
            const firstColumn = columnOf(region.first_column);
            return {
                firstRow,
                endRow: Math.max(firstRow, rowOf(region.last_row)) + 1,
                firstColumn,
                endColumn: Math.max(firstColumn, columnOf(region.last_column)) + 1,
            };
        }
        {%- endif %}
        {%- if annotations %}

        // The opacity of an annotation at a time: a ramp at each end for a fade,
        // and no ramp for an instant transition.
        function annotationOpacity(annotation, time) {
            const transition = annotation.transition || {};
            return rampAt(annotation, transition.kind === 'fade' ? transition.seconds : 0, time);
        }

        // The width of the border of a box, in pixels.
        const BOX_BORDER = 2;
        // The length of an arrow, in cell heights. An arrow is one cell height wide.
        const ARROW_LENGTH = 3;
        // For each direction of an arrow: the degrees that turn it from right to
        // that direction, and the point of the cell that its tip touches, as
        // parts of the width and the height of the cell.
        const ARROWS = {
            up: { turn: 270, x: 0.5, y: 1 },
            down: { turn: 90, x: 0.5, y: 0 },
            left: { turn: 180, x: 1, y: 0.5 },
            right: { turn: 0, x: 0, y: 0.5 },
        };

        // The CSS of `highlight` on a screen of `rows` by `columns` cells of
        // `cellWidth` by `cellHeight` pixels. A row or a column outside the screen
        // becomes the last one.
        function highlightStyle(highlight, { rows, columns, cellWidth, cellHeight }) {
            const area = (left, top, width, height) => ({
                left: `${left}px`,
                top: `${top}px`,
                width: `${width}px`,
                height: `${height}px`,
            });
            if (highlight.kind === 'arrow') {
                const { turn, x, y } = ARROWS[highlight.direction];
                const { row, column } = highlight;
                const cell = regionCells({ first_row: row, first_column: column }, { rows, columns });
                const tipX = (cell.firstColumn + x) * cellWidth;
                const tipY = (cell.firstRow + y) * cellHeight;
                const length = ARROW_LENGTH * cellHeight;
                return {
                    ...area(tipX - length, tipY - cellHeight / 2, length, cellHeight),
                    backgroundColor: highlight.color,
                    transform: `rotate(${turn}deg)`,
                };
            }
            const cells = regionCells(highlight, { rows, columns });
            const top = cells.firstRow * cellHeight;
            const bottom = cells.endRow * cellHeight;
            if (highlight.kind === 'rows') {
                const stops = [
                    `${DIM_COLOR} ${top}px`,
                    `transparent ${top}px`,
                    `transparent ${bottom}px`,
                    `${DIM_COLOR} ${bottom}px`,
                ];
                return {
                    ...area(0, 0, columns * cellWidth, rows * cellHeight),
                    background: `linear-gradient(${stops.join(', ')})`,
                };
            }
            const left = cells.firstColumn * cellWidth;
            const right = cells.endColumn * cellWidth;
            return {
                ...area(
                    left - BOX_BORDER,
                    top - BOX_BORDER,
                    right - left + 2 * BOX_BORDER,
                    bottom - top + 2 * BOX_BORDER,
                ),
                border: `${BOX_BORDER}px solid ${highlight.color}`,
            };
        }

        // The place of an annotation in its area. A dim area goes under a box and an
        // arrow, thus it never makes them dim. Each text is in a different area.
        function layerOf(annotation) {
            return annotation.highlight && annotation.highlight.kind === 'rows' ? 0 : 1;
        }

        // The annotations over and beside the terminal. A text above or below goes
        // into a band. The highlights go into a layer over the screen, and the
        // overlay texts go into a second layer.
        class AnnotationLayer {
            constructor(terminal, annotations, duration) {
                this.terminal = terminal;
                this.items = [];
                // The layers over the screen and the bands. Each one is as wide as
                // the screen.
                this.areas = [];
                this.end = 0;
                const host = document.getElementById('terminal');
                let bandAbove = null;
                let bandBelow = null;
                let highlights = null;
                let overlay = null;
                // The sort is stable, thus in one place a later annotation is on top.
                const list = Array.isArray(annotations) ? [...annotations] : [];
                list.sort((one, other) => layerOf(one) - layerOf(other));
                for (const annotation of list) {
                    if (!showsForATime(annotation)) continue;
                    const highlight = annotation.highlight;
                    if (!highlight && typeof annotation.text !== 'string') continue;
                    const style = annotation.style || {};
                    const position = annotation.position || {};
                    const element = document.createElement('div');
                    if (highlight) {
                        element.className = `highlight highlight-${highlight.kind}`;
                    } else {
                        element.className = 'annotation';
                        element.textContent = annotation.text;
                        element.style.backgroundColor = style.background;
                        element.style.color = style.foreground;
                        element.style.borderRadius = `${clampNumber(style.corner_radius, 0, 2, 0)}em`;
                    }
                    let isOverlay = false;
                    if (position.kind === 'above') {
                        if (!bandAbove) {
                            bandAbove = this.makeArea('annotation-band');
                            host.parentNode.insertBefore(bandAbove, host);
                        }
                        bandAbove.appendChild(element);
                    } else if (position.kind === 'below') {
                        if (!bandBelow) {
                            bandBelow = this.makeArea('annotation-band');
                            host.parentNode.insertBefore(bandBelow, host.nextSibling);
                        }
                        bandBelow.appendChild(element);
                    } else if (highlight) {
                        if (!highlights) {
                            highlights = this.makeArea('highlight-overlay');
                            host.appendChild(highlights);
                        }
                        highlights.appendChild(element);
                        isOverlay = true;
                    } else {
                        if (!overlay) {
                            overlay = this.makeArea('annotation-overlay');
                            host.appendChild(overlay);
                        }
                        overlay.appendChild(element);
                        isOverlay = true;
                    }
                    this.items.push({ annotation, element, position, isOverlay });
                    this.end = Math.max(this.end, Math.min(annotation.start + annotation.duration, duration));
                }
                this.layout();
            }

            // A new element of the class `className` that `layout` keeps as wide as
            // the screen.
            makeArea(className) {
                const area = document.createElement('div');
                area.className = className;
                this.areas.push(area);
                return area;
            }

            // Give each layer and each band the width of the screen, and each text
            // the font size of the terminal. Then put each overlay text at its row
            // and column of the screen, and each highlight over its region.
            layout() {
                const terminal = this.terminal;
                const grid = screenGrid(terminal);
                for (const area of this.areas) {
                    area.style.width = `${grid.width}px`;
                }
                for (const item of this.items) {
                    const highlight = item.annotation.highlight;
                    if (!highlight) {
                        const style = item.annotation.style || {};
                        item.element.style.fontSize = `${terminal.options.fontSize * clampNumber(style.font_scale, 0.25, 4, 1)}px`;
                    }
                    if (!item.isOverlay) continue;
                    if (highlight) {
                        Object.assign(item.element.style, highlightStyle(highlight, grid));
                        continue;
                    }
                    const { row, column } = item.position;
                    const cell = regionCells({ first_row: row, first_column: column }, grid);
                    item.element.style.left = `${cell.firstColumn * grid.cellWidth}px`;
                    item.element.style.top = `${cell.firstRow * grid.cellHeight}px`;
                }
            }

            // Show each annotation at the opacity that it has at `time`.
            draw(time) {
                for (const item of this.items) {
                    const opacity = annotationOpacity(item.annotation, time);
                    item.element.style.opacity = String(opacity);
                    item.element.style.visibility = opacity > 0 ? 'visible' : 'hidden';
                }
            }
        }
        {%- endif %}
        {%- if zooms %}

        // The largest level of a zoom.
        const MAX_ZOOM_LEVEL = 8;

        // How far the view is on its way into the region of `zoom` at `time`, from
        // 0 to 1. It starts slowly and stops slowly.
        function zoomProgress(zoom, time) {
            const part = rampAt(zoom, zoom.transition_duration, time);
            return part * part * (3 - 2 * part);
        }

        // The view of `zoom` at its full level: the scale of the screen, and its
        // move in pixels. The center of the region goes to the center of the view,
        // but the view never shows a place outside the screen. The scale is the
        // level, or less for a region that does not fit into the view at the level.
        function zoomTarget(zoom, cells, { rows, columns, width, height, cellWidth, cellHeight }) {
            const { firstRow, endRow, firstColumn, endColumn } = cells;
            const scale = Math.min(
                clampNumber(zoom.level, 1, MAX_ZOOM_LEVEL, 1),
                columns / (endColumn - firstColumn),
                rows / (endRow - firstRow),
            );
            const move = (size, center) =>
                Math.min(0, Math.max(size * (1 - scale), size / 2 - scale * center));
            return {
                scale,
                x: move(width, (firstColumn + endColumn) / 2 * cellWidth),
                y: move(height, (firstRow + endRow) / 2 * cellHeight),
            };
        }

        // The zooms of the recording. A transform of the terminal moves the view,
        // and the layers over the terminal are its children, thus they move too.
        // One more layer dims the cells outside the region of each zoom.
        class ZoomLayer {
            constructor(terminal, zooms, duration) {
                this.terminal = terminal;
                this.host = document.getElementById('terminal');
                this.overlay = document.createElement('div');
                this.overlay.className = 'zoom-overlay';
                this.host.appendChild(this.overlay);
                this.end = 0;
                const list = (Array.isArray(zooms) ? zooms : []).filter(showsForATime);
                // The latest start is first. Of two zooms with one start, the last
                // one of the file is first.
                list.sort((one, other) => one.start - other.start).reverse();
                this.items = list.map((zoom) => {
                    const element = document.createElement('div');
                    element.className = 'zoom-dim';
                    this.overlay.appendChild(element);
                    this.end = Math.max(this.end, Math.min(zoom.start + zoom.duration, duration));
                    return { zoom, element, target: null };
                });
                this.layout();
            }

            // Put the dim of each zoom around its region, and compute its view.
            layout() {
                this.grid = screenGrid(this.terminal);
                const { width, height, cellWidth, cellHeight } = this.grid;
                this.overlay.style.width = `${width}px`;
                for (const item of this.items) {
                    const cells = regionCells(item.zoom.region || {}, this.grid);
                    item.target = zoomTarget(item.zoom, cells, this.grid);
                    // The shadow goes around the region, and it covers the screen from
                    // each place on it.
                    Object.assign(item.element.style, {
                        left: `${cells.firstColumn * cellWidth}px`,
                        top: `${cells.firstRow * cellHeight}px`,
                        width: `${(cells.endColumn - cells.firstColumn) * cellWidth}px`,
                        height: `${(cells.endRow - cells.firstRow) * cellHeight}px`,
                        boxShadow: `0 0 0 ${width + height}px ${DIM_COLOR}`,
                    });
                }
            }

            // Show the view at `time`. A zoom goes over each zoom that starts before
            // it: it gets its progress, and the earlier zooms share the rest. Thus
            // the view goes from one region to the next one with no jump, except
            // for a transition of 0 s.
            draw(time) {
                let [x, y, scale, rest] = [0, 0, 1, 1];
                for (const { zoom, element, target } of this.items) {
                    const weight = rest * zoomProgress(zoom, time);
                    rest -= weight;
                    x += weight * target.x;
                    y += weight * target.y;
                    scale += weight * (target.scale - 1);
                    element.style.opacity = String(weight);
                    element.style.visibility = weight > 0 ? 'visible' : 'hidden';
                }
                const { style } = this.host;
                const container = this.host.parentNode.style;
                if (!(scale > 1)) {
                    container.overflow = 'visible';
                    style.transform = 'none';
                    style.clipPath = 'none';
                    style.pointerEvents = 'auto';
                    return;
                }
                // A transform makes the scroll area of the page larger, also where
                // the `clip-path` of the terminal hides it.
                container.overflow = 'clip';
                style.transform = `translate(${x}px, ${y}px) scale(${scale})`;
                // xterm.js finds the cell of the pointer with the cell size before
                // the transform, thus a scaled terminal gets no pointer.
                style.pointerEvents = 'none';
                // The clip is in the coordinates before the transform.
                const [left, right] = [0, this.grid.width].map((edge) => `${(edge - x) / scale}px`);
                const [top, bottom] = [0, this.grid.height].map((edge) => `${(edge - y) / scale}px`);
                style.clipPath =
                    `polygon(${left} ${top}, ${right} ${top}, ${right} ${bottom}, ${left} ${bottom})`;
            }
        }
        {%- endif %}

        class TerminalPlayer {
            constructor(recording) {
                this.recording = recording;
                this.events = recording.events;
                this.currentEventIndex = 0;
                this.isPlaying = false;
                this.playbackSpeed = 1.0;
                this.startTime = null;
                this.pausedAt = 0;
                
                // Initialize xterm.js
                this.terminal = new Terminal({
                    cols: recording.width,
                    rows: recording.height,
                    theme: {
                        background: '{{ theme.background }}',
                        foreground: '{{ theme.foreground }}',
                        cursor: '{{ theme.foreground }}',
                        black: '{{ theme.black }}',
                        red: '{{ theme.red }}',
                        green: '{{ theme.green }}',
                        yellow: '{{ theme.yellow }}',
                        blue: '{{ theme.blue }}',
                        magenta: '{{ theme.magenta }}',
                        cyan: '{{ theme.cyan }}',
                        white: '{{ theme.white }}',
                        brightBlack: '{{ theme.bright_black }}',
                        brightRed: '{{ theme.bright_red }}',
                        brightGreen: '{{ theme.bright_green }}',
                        brightYellow: '{{ theme.bright_yellow }}',
                        brightBlue: '{{ theme.bright_blue }}',
                        brightMagenta: '{{ theme.bright_magenta }}',
                        brightCyan: '{{ theme.bright_cyan }}',
                        brightWhite: '{{ theme.bright_white }}'
                    },
                    fontFamily: '"JetBrains Mono", "Monaco", "Menlo", "Ubuntu Mono", monospace',
                    fontSize: 14,
                    lineHeight: 1.2,
                    cursorBlink: false,
                    disableStdin: true,
                    allowProposedApi: true
                });
                
                // Initialize fit addon
                this.fitAddon = new FitAddon.FitAddon();
                this.terminal.loadAddon(this.fitAddon);
                
                // Open terminal in the DOM
                this.terminal.open(document.getElementById('terminal'));
                {%- if fixed_grid %}
                this.fontSize = this.terminal.options.fontSize;
                this.fitFont();
                {%- else %}
                this.fitAddon.fit();
                {%- endif %}
                
                // Get DOM elements
                this.playPauseBtn = document.getElementById('play-pause');
                this.progressBar = document.getElementById('progress');
                this.currentTimeDisplay = document.getElementById('current-time');
                this.speedSelect = document.getElementById('speed');
                
                this.renderChapterMarkers();
                {%- if annotations %}
                this.annotationLayer = new AnnotationLayer(this.terminal, recording.annotations, recording.duration);
                {%- endif %}
                {%- if zooms %}
                this.zoomLayer = new ZoomLayer(this.terminal, recording.zooms, recording.duration);
                {%- endif %}
                this.bindEvents();
                this.updateDisplay();
            }

            {%- if fixed_grid %}
            // An annotation and a zoom name the cells of the recording. Thus the
            // terminal keeps the size of the recording, and a recording that is wider
            // than the page gets a smaller font.
            fitFont() {
                const { terminal, fitAddon } = this;
                terminal.options.fontSize = this.fontSize;
                for (;;) {
                    // The columns that fit into the page at the current font size.
                    const fitting = fitAddon.proposeDimensions();
                    const size = terminal.options.fontSize;
                    if (!(fitting && fitting.cols < terminal.cols) || size <= FONT_STEP) return;
                    // The width of a cell does not change exactly as the font size
                    // does, thus take the estimate and measure again.
                    const estimate = Math.ceil(size * fitting.cols / terminal.cols / FONT_STEP) * FONT_STEP;
                    terminal.options.fontSize = Math.max(FONT_STEP, Math.min(size - FONT_STEP, estimate));
                }
            }
            {%- endif %}

            renderChapterMarkers() {
                const chapters = Array.isArray(this.recording.chapters) ? this.recording.chapters : [];
                const duration = this.recording.duration;
                if (!(duration > 0)) return;
                const container = document.getElementById('chapter-markers');
                for (const chapter of chapters) {
                    // Like the video export, keep only a chapter inside the recording.
                    const time = chapter.time;
                    if (!(Number.isFinite(time) && time >= 0 && time <= duration)) continue;
                    const percent = time / duration * 100;
                    const label = `${chapter.label} (${formatTime(chapter.time)})`;
                    const marker = document.createElement('button');
                    marker.type = 'button';
                    marker.className = 'chapter-marker';
                    marker.style.left = `${percent}%`;
                    marker.title = label;
                    marker.setAttribute('aria-label', label);
                    marker.addEventListener('click', () => this.seekTo(chapter.time));
                    container.appendChild(marker);
                }
            }
            
            bindEvents() {
                this.playPauseBtn.addEventListener('click', () => this.togglePlayPause());
                document.getElementById('restart').addEventListener('click', () => this.restart());
                document.getElementById('step-back').addEventListener('click', () => this.stepBack());
                document.getElementById('step-forward').addEventListener('click', () => this.stepForward());
                this.speedSelect.addEventListener('change', (e) => {
                    const time = this.getCurrentTime();
                    this.playbackSpeed = parseFloat(e.target.value);
                    if (this.isPlaying) {
                        this.startClockAt(time);
                    }
                });
                
                document.addEventListener('keydown', (e) => {
                    if (e.code === 'Space') {
                        e.preventDefault();
                        this.togglePlayPause();
                    } else if (e.code === 'ArrowLeft') {
                        e.preventDefault();
                        this.stepBack();
                    } else if (e.code === 'ArrowRight') {
                        e.preventDefault();
                        this.stepForward();
                    }
                });
                
                // Handle window resize
                window.addEventListener('resize', () => {
                    {%- if fixed_grid %}
                    this.fitFont();
                    {%- else %}
                    this.fitAddon.fit();
                    {%- endif %}
                    {%- if annotations %}
                    this.annotationLayer.layout();
                    {%- endif %}
                    {%- if zooms %}
                    this.zoomLayer.layout();
                    this.zoomLayer.draw(this.getCurrentTime());
                    {%- endif %}
                });
            }
            
            togglePlayPause() {
                if (this.isPlaying) {
                    this.pause();
                } else {
                    this.play();
                }
            }
            
            play() {
                this.isPlaying = true;
                this.playPauseBtn.textContent = '⏸️ Pause';
                this.startClockAt(this.pausedAt);
                this.animate();
            }
            
            // Set startTime so that getCurrentTime() gives `time` now, at the
            // current playbackSpeed.
            startClockAt(time) {
                this.startTime = Date.now() - time * 1000 / this.playbackSpeed;
            }
            
            pause() {
                // Read the time first: with isPlaying false, getCurrentTime()
                // gives the old pausedAt.
                this.pausedAt = this.getCurrentTime();
                this.isPlaying = false;
                this.playPauseBtn.textContent = '▶️ Play';
            }
            
            restart() {
                const wasPlaying = this.isPlaying;
                this.pause();
                this.currentEventIndex = 0;
                this.pausedAt = 0;
                this.terminal.reset();
                this.terminal.clear();
                this.updateDisplay();
                if (wasPlaying) {
                    this.play();
                }
            }
            
            stepBack() {
                const targetTime = Math.max(0, this.getCurrentTime() - 5);
                this.seekTo(targetTime);
            }
            
            stepForward() {
                const targetTime = Math.min(this.recording.duration, this.getCurrentTime() + 5);
                this.seekTo(targetTime);
            }
            
            seekTo(time) {
                const wasPlaying = this.isPlaying;
                this.pause();
                
                this.currentEventIndex = 0;
                this.terminal.reset();
                this.terminal.clear();
                
                // Replay all events up to the target time
                for (let i = 0; i < this.events.length; i++) {
                    if (this.events[i].time <= time) {
                        if (this.events[i].type === 'o') {
                            this.terminal.write(this.events[i].data);
                        }
                        this.currentEventIndex = i + 1;
                    } else {
                        break;
                    }
                }
                
                this.pausedAt = time;
                this.updateDisplay();
                
                if (wasPlaying) {
                    this.play();
                }
            }
            
            getCurrentTime() {
                if (this.isPlaying && this.startTime) {
                    return (Date.now() - this.startTime) / 1000 * this.playbackSpeed;
                }
                return this.pausedAt;
            }
            
            animate() {
                if (!this.isPlaying) return;
                
                const currentTime = this.getCurrentTime();
                
                while (this.currentEventIndex < this.events.length && 
                       this.events[this.currentEventIndex].time <= currentTime) {
                    const event = this.events[this.currentEventIndex];
                    if (event.type === 'o') {
                        this.terminal.write(event.data);
                    }
                    this.currentEventIndex++;
                }
                
                this.updateDisplay();
                
                if (this.currentEventIndex >= this.events.length
                    {%- if annotations %}
                    && currentTime >= this.annotationLayer.end
                    {%- endif %}
                    {%- if zooms %}
                    && currentTime >= this.zoomLayer.end
                    {%- endif %}) {
                    this.pause();
                    return;
                }
                
                requestAnimationFrame(() => this.animate());
            }
            
            updateDisplay() {
                const currentTime = this.getCurrentTime();
                const progress = (currentTime / this.recording.duration) * 100;
                this.progressBar.style.width = `${Math.min(100, progress)}%`;
                
                this.currentTimeDisplay.textContent = formatTime(currentTime);
                {%- if annotations %}
                this.annotationLayer.draw(currentTime);
                {%- endif %}
                {%- if zooms %}
                this.zoomLayer.draw(currentTime);
                {%- endif %}
            }
        }
        
        const recording = {{ recording_data | safe }};
        const player = new TerminalPlayer(recording);
    </script>
</body>
</html>"#;

/// The name of the page template.
///
/// minijinja turns on its HTML escape only for a name that ends in `.html`,
/// `.htm`, or `.xml`. Thus the title of a recording cannot add markup to the
/// page. `recording_data` goes into the script with `| safe`, and the other
/// values are numbers and theme colors, which the escape does not change.
const TEMPLATE_NAME: &str = "main.html";

/// Build the HTML page of a recording.
///
/// # Errors
///
/// Returns an error when the recording data cannot be serialized or compressed,
/// or when the template cannot be rendered.
fn render_page(recording: &Recording, theme: &str, compress: bool) -> Result<String> {
    // Get theme colors
    let theme_colors = WebTheme::named(theme);

    // Prepare recording data
    let recording_data = if compress {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        serde_json::to_writer(&mut encoder, recording)
            .context("Failed to compress recording data")?;
        let compressed = encoder.finish().context("Failed to finish compression")?;
        format!(
            "JSON.parse(pako.inflate(Uint8Array.from(atob('{}'), c => c.charCodeAt(0)), {{ to: 'string' }}))",
            general_purpose::STANDARD.encode(&compressed)
        )
    } else {
        // Write each `<` as `\u003c`. A `<` occurs only inside a JSON string,
        // where the escape gives the same text. Thus no `</script`, `<!--`, or
        // `<script` in the data can end the script or change how the HTML
        // tokenizer reads it.
        serde_json::to_string(recording)
            .context("Failed to serialize recording")?
            .replace('<', r"\u003c")
    };

    // Format duration
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the duration is a count of seconds; the saturating float cast clamps a negative or NaN duration from a corrupt recording to 0:00"
    )]
    let duration_total_seconds = recording.duration as u64;
    let duration_minutes = duration_total_seconds / 60;
    let duration_seconds = duration_total_seconds % 60;
    let duration_formatted = format!("{}:{:02}", duration_minutes, duration_seconds);

    // Create template environment
    let mut env = Environment::new();
    env.add_template(TEMPLATE_NAME, HTML_TEMPLATE)?;
    let template = env.get_template(TEMPLATE_NAME)?;

    let has_annotations = !recording.annotations.is_empty();
    let has_zooms = !recording.zooms.is_empty();

    // Render HTML
    template
        .render(context! {
            title => recording.title,
            duration => recording.duration,
            duration_formatted => duration_formatted,
            events_count => recording.events.len(),
            recording_data => recording_data,
            annotations => has_annotations,
            zooms => has_zooms,
            // An annotation and a zoom name cells, thus the terminal keeps the
            // columns and the rows of the recording.
            fixed_grid => has_annotations || has_zooms,
            theme => theme_colors,
        })
        .context("Failed to render the page")
}

pub async fn export_web(
    input: PathBuf,
    output: Option<PathBuf>,
    theme: String,
    compress: bool,
) -> Result<()> {
    let recording = Recording::load(&input)?;

    let output_path = output.unwrap_or_else(|| {
        let mut path = input.clone();
        path.set_extension("html");
        path
    });

    let html = render_page(&recording, &theme, compress)?;

    // Write output file
    let mut output_file = File::create(&output_path).context("Failed to create output file")?;
    output_file
        .write_all(html.as_bytes())
        .context("Failed to write HTML file")?;

    println!("Web export saved to: {}", output_path.display());

    Ok(())
}

/// The colors of one theme, as the CSS hex strings (`#rrggbb`) that the HTML
/// template and xterm.js read.
///
/// The values come from the palettes of [`TerminalTheme`], so the web export and
/// the video export use one copy of each palette.
#[derive(Debug, serde::Serialize)]
struct WebTheme {
    background: String,
    foreground: String,
    black: String,
    red: String,
    green: String,
    yellow: String,
    blue: String,
    magenta: String,
    cyan: String,
    white: String,
    bright_black: String,
    bright_red: String,
    bright_green: String,
    bright_yellow: String,
    bright_blue: String,
    bright_magenta: String,
    bright_cyan: String,
    bright_white: String,
}

impl WebTheme {
    /// Gives the palette that `name` selects, as CSS hex strings.
    ///
    /// The web export matches a name exactly, and an unknown name gives the
    /// `auto` palette. [`TerminalTheme::from_name`] is not used, because it
    /// ignores case: `Dracula` gives the black palette here and the Dracula
    /// palette in the video export. Issue #768 keeps the HTML unchanged.
    fn named(name: &str) -> Self {
        let palette = match name {
            "dracula" => TerminalTheme::dracula(),
            "monokai" => TerminalTheme::monokai(),
            "solarized-dark" => TerminalTheme::solarized_dark(),
            "solarized-light" => TerminalTheme::solarized_light(),
            _ => TerminalTheme::auto(),
        };
        Self::from_palette(&palette)
    }

    /// Writes each color of `palette` as a CSS hex string.
    fn from_palette(palette: &TerminalTheme) -> Self {
        Self {
            background: css_hex(palette.background),
            foreground: css_hex(palette.foreground),
            black: css_hex(palette.black),
            red: css_hex(palette.red),
            green: css_hex(palette.green),
            yellow: css_hex(palette.yellow),
            blue: css_hex(palette.blue),
            magenta: css_hex(palette.magenta),
            cyan: css_hex(palette.cyan),
            white: css_hex(palette.white),
            bright_black: css_hex(palette.bright_black),
            bright_red: css_hex(palette.bright_red),
            bright_green: css_hex(palette.bright_green),
            bright_yellow: css_hex(palette.bright_yellow),
            bright_blue: css_hex(palette.bright_blue),
            bright_magenta: css_hex(palette.bright_magenta),
            bright_cyan: css_hex(palette.bright_cyan),
            bright_white: css_hex(palette.bright_white),
        }
    }
}

/// Writes an RGB color as a lowercase CSS hex string, for example `#ff5555`.
fn css_hex((red, green, blue): (u8, u8, u8)) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

#[cfg(test)]
mod tests {
    use super::render_page;
    use termvideo::annotation::{Annotation, AnnotationTransition, TextAnnotation};
    use termvideo::{Chapter, Event, EventType};

    use crate::Recording;
    use base64::{engine::general_purpose, Engine as _};
    use std::io::Read;
    use std::path::PathBuf;

    const LABEL_JAPANESE: &str = "日本語テスト";
    const LABEL_CAFE: &str = "café 🎉";
    const LABEL_SCRIPT_END: &str = "</script><b>x";
    const LABEL_COMMENT_SCRIPT: &str = "<!--<script>";
    const THEME: &str = "auto";
    const TITLE_SCRIPT: &str = "</title><script>alert(1)</script>";
    /// `TITLE_SCRIPT` after the HTML escape of minijinja, which also writes
    /// each `/` as a character reference.
    const TITLE_SCRIPT_ESCAPED: &str =
        "&lt;&#x2f;title&gt;&lt;script&gt;alert(1)&lt;&#x2f;script&gt;";
    /// The names of the themes that `render_page` knows.
    const THEMES: [&str; 5] = [
        "auto",
        "dracula",
        "monokai",
        "solarized-dark",
        "solarized-light",
    ];
    /// The character references that the HTML escape of minijinja writes.
    const ESCAPE_REFERENCES: [&str; 6] = ["&lt;", "&gt;", "&amp;", "&quot;", "&#x27;", "&#x2f;"];

    /// The smallest fakes that the player script needs when it loads.
    ///
    /// Each fake element is created on first use. It stores the listeners that
    /// the script adds, so the epilogue can fire a click.
    const NODE_PRELUDE: &str = r#"
function makeElement(tagName) {
    return {
        tagName,
        style: {},
        textContent: '',
        className: '',
        children: [],
        parentNode: null,
        attributes: {},
        listeners: {},
        get nextSibling() {
            if (!this.parentNode) { return null; }
            const siblings = this.parentNode.children;
            return siblings[siblings.indexOf(this) + 1] || null;
        },
        appendChild(child) { child.parentNode = this; this.children.push(child); },
        insertBefore(child, reference) {
            child.parentNode = this;
            const at = reference ? this.children.indexOf(reference) : -1;
            if (at < 0) { this.children.push(child); } else { this.children.splice(at, 0, child); }
        },
        addEventListener(type, fn) { this.listeners[type] = fn; },
        setAttribute(name, value) { this.attributes[name] = value; },
    };
}
const elementsById = {};
const page = makeElement('div');
const document = {
    getElementById(id) {
        if (!elementsById[id]) {
            elementsById[id] = makeElement('div');
            if (id === 'terminal') { page.appendChild(elementsById[id]); }
        }
        return elementsById[id];
    },
    createElement(tag) { return makeElement(tag); },
    addEventListener() {},
};
const window = {
    listeners: {},
    addEventListener(type, fn) { this.listeners[type] = fn; },
};
// The room that the page has for the terminal, in pixels. A test can change it.
const viewport = { width: 1360, height: 620 };
// A cell is 10 by 20 pixels at the font size 14, and it scales with the font size.
// Thus a screen of 80 columns and 24 rows is 800 by 480 pixels.
function cellSize(options) {
    return { width: options.fontSize * 10 / 14, height: options.fontSize * 20 / 14 };
}
class Terminal {
    constructor(options) {
        this.options = options;
        this.cols = options.cols;
        this.rows = options.rows;
        const terminal = this;
        const screen = {
            get offsetWidth() { return terminal.cols * cellSize(terminal.options).width; },
            get offsetHeight() { return terminal.rows * cellSize(terminal.options).height; },
        };
        this.element = {
            querySelector(selector) {
                return selector === '.xterm-screen' ? screen : null;
            },
        };
    }
    loadAddon(addon) { addon.activate(this); }
    open() {}
    write() {}
    reset() {}
    clear() {}
}
// As the real addon does, `fit` gives the terminal the columns and the rows that
// fill the room of the page.
const FitAddon = {
    FitAddon: class {
        activate(terminal) { this.terminal = terminal; }
        proposeDimensions() {
            const cell = cellSize(this.terminal.options);
            return {
                cols: Math.max(2, Math.floor(viewport.width / cell.width)),
                rows: Math.max(1, Math.floor(viewport.height / cell.height)),
            };
        }
        fit() { Object.assign(this.terminal, this.proposeDimensions()); }
    },
};
const requestAnimationFrame = () => 0;
const pako = {};
// The layer `className` of the terminal. A layer that does not exist gives an
// empty element, thus a test fails at its assertion.
function terminalLayer(className) {
    const layers = document.getElementById('terminal').children;
    return layers.find((layer) => layer.className === className) || makeElement('div');
}
"#;

    /// Print the markers, click the second one, and print where the player stands.
    const NODE_EPILOGUE: &str = r#"
const markers = document.getElementById('chapter-markers').children;
console.log(JSON.stringify(markers.map((m) => ({
    left: m.style.left,
    title: m.title,
    ariaLabel: m.attributes['aria-label'],
    type: m.type,
    className: m.className,
}))));
markers[1].listeners.click();
console.log(String(player.pausedAt));
"#;

    fn recording(chapters: Vec<Chapter>) -> Recording {
        Recording {
            version: 2,
            width: 80,
            height: 24,
            timestamp: 0.0,
            duration: 10.0,
            command: String::from("sh"),
            title: String::from("demo"),
            env: std::collections::HashMap::new(),
            events: Vec::new(),
            chapters,
            annotations: Vec::new(),
            zooms: Vec::new(),
        }
    }

    fn chapter(time: f64, label: &str) -> Chapter {
        Chapter {
            time,
            label: label.to_string(),
        }
    }

    fn two_chapters() -> Vec<Chapter> {
        vec![chapter(2.5, LABEL_JAPANESE), chapter(5.0, LABEL_CAFE)]
    }

    fn page(recording: &Recording, compress: bool) -> String {
        render_page(recording, THEME, compress).expect("the page renders")
    }

    /// Find the real `node` on the `PATH` of this test process.
    fn node() -> PathBuf {
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path)
            .map(|dir| dir.join("node"))
            .find(|candidate| candidate.is_file())
            .unwrap_or_else(|| panic!("these tests need Node.js on PATH"))
    }

    /// Give the text of the last `<script>` element that has no `src`.
    fn inline_script(page: &str) -> &str {
        let open = "<script>";
        let (_, after) = page
            .rsplit_once(open)
            .expect("the page has an inline script");
        let (script, _) = after
            .split_once("</script>")
            .expect("the inline script ends");
        script
    }

    #[test]
    fn a_page_embeds_the_chapters_in_its_recording_data() {
        let html = page(&recording(two_chapters()), false);
        assert!(html.contains(r#""chapters":[{"time":"#), "no chapters key");
        assert!(html.contains(LABEL_JAPANESE));
        assert!(html.contains(LABEL_CAFE));
    }

    #[test]
    fn a_compressed_page_embeds_the_chapters_too() {
        let html = page(&recording(two_chapters()), true);
        let (_, after) = html.split_once("atob('").expect("atob call");
        let (encoded, _) = after.split_once("')").expect("end of base64");
        let packed = general_purpose::STANDARD
            .decode(encoded)
            .expect("valid base64");
        let mut json = String::new();
        flate2::read::GzDecoder::new(packed.as_slice())
            .read_to_string(&mut json)
            .expect("valid gzip");
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");
        let labels: Vec<&str> = value["chapters"]
            .as_array()
            .expect("chapters array")
            .iter()
            .filter_map(|c| c["label"].as_str())
            .collect();
        assert_eq!(labels, vec![LABEL_JAPANESE, LABEL_CAFE]);
    }

    #[test]
    fn the_page_escapes_the_title() {
        let mut titled = recording(Vec::new());
        titled.title = String::from(TITLE_SCRIPT);
        for compress in [false, true] {
            let html = page(&titled, compress);
            let head = html
                .lines()
                .find(|line| line.contains("<title>"))
                .unwrap_or_default();
            assert!(
                html.contains(&format!("<title>{TITLE_SCRIPT_ESCAPED}</title>")),
                "compress {compress}: {head}"
            );
            assert!(
                html.contains(&format!("<h1>{TITLE_SCRIPT_ESCAPED}</h1>")),
                "compress {compress}: the h1 holds the raw title"
            );
            assert!(
                !html.contains("<script>alert(1)"),
                "compress {compress}: the title added a script"
            );
        }
    }

    #[test]
    fn the_escape_changes_no_other_value_of_the_page() {
        for theme in THEMES {
            for compress in [false, true] {
                let html = render_page(&recording(two_chapters()), theme, compress)
                    .expect("the page renders");
                for reference in ESCAPE_REFERENCES {
                    assert!(
                        !html.contains(reference),
                        "theme {theme}, compress {compress}: the page holds {reference}"
                    );
                }
                assert!(
                    html.contains("<p>Duration: 10.0s | 0 events</p>"),
                    "theme {theme}, compress {compress}: the duration line changed"
                );
                assert!(
                    html.contains(r#"<span id="total-time">0:10</span>"#),
                    "theme {theme}, compress {compress}: the total time changed"
                );
            }
        }
    }

    #[test]
    fn a_label_cannot_end_the_script() {
        let html = page(&recording(vec![chapter(1.0, LABEL_SCRIPT_END)]), false);
        assert!(!html.contains("</script><b>"), "label ended the script");
    }

    #[test]
    fn a_label_cannot_put_the_script_into_an_escaped_state() {
        // In script data, `<!--` and then `<script` make the HTML tokenizer
        // read the closing `</script>` of the page as text.
        let html = page(&recording(vec![chapter(1.0, LABEL_COMMENT_SCRIPT)]), false);
        let (_, data) = html
            .split_once("const recording = ")
            .expect("the recording data");
        let (json, _) = data
            .split_once(";\n")
            .expect("the end of the recording data");
        assert!(!json.contains("<!--"), "{json}");
        assert!(!json.to_ascii_lowercase().contains("<script"), "{json}");
        let value: serde_json::Value = serde_json::from_str(json).expect("valid json");
        assert_eq!(value["chapters"][0]["label"], LABEL_COMMENT_SCRIPT);
    }

    #[test]
    fn event_data_cannot_end_the_script_or_put_it_into_an_escaped_state() {
        let data = "</script><script>alert(1)</script><!--<script>";
        let mut with_event = recording(Vec::new());
        with_event.events.push(Event {
            time: 0.5,
            event_type: EventType::Output,
            data: data.to_string(),
        });
        let html = page(&with_event, false);
        let (_, after) = html
            .split_once("const recording = ")
            .expect("the recording data");
        let (json, _) = after
            .split_once(";\n")
            .expect("the end of the recording data");
        assert!(!json.contains('<'), "{json}");
        let value: serde_json::Value = serde_json::from_str(json).expect("valid json");
        assert_eq!(value["events"][0]["data"], data);
    }

    #[test]
    fn a_recording_with_no_chapter_embeds_no_chapters_key() {
        let html = page(&recording(Vec::new()), false);
        assert!(!html.contains(r#""chapters""#));
    }

    #[test]
    fn recording_json_without_chapters_loads_with_none() {
        let json = serde_json::to_string(&recording(Vec::new())).expect("serializes");
        assert!(!json.contains("chapters"));
        let loaded: Recording = serde_json::from_str(&json).expect("loads");
        assert!(loaded.chapters.is_empty());
    }

    #[test]
    fn recording_json_with_chapters_loads_them() {
        let json = serde_json::to_string(&recording(two_chapters())).expect("serializes");
        let loaded: Recording = serde_json::from_str(&json).expect("loads");
        assert_eq!(loaded.chapters.len(), 2);
        assert_eq!(loaded.chapters[1].label, LABEL_CAFE);
        assert!((loaded.chapters[0].time - 2.5).abs() < f64::EPSILON);
    }

    /// The JSON that the `nle` editor writes for three annotations, one of each position.
    const ANNOTATIONS_JSON: &str = r##"[
        {"start":1.5,"duration":3.0,"text":"Watch the error on line 3","position":{"kind":"overlay","row":2,"column":10},"style":{"background":"#ffd75f","foreground":"#1e1e1e","font_scale":1.0,"corner_radius":0.5},"transition":{"kind":"fade","seconds":0.25}},
        {"start":0.0,"duration":2.0,"text":"Above","position":{"kind":"above"},"style":{"background":"#000000","foreground":"#ffffff","font_scale":2.0,"corner_radius":0.0},"transition":{"kind":"instant"}},
        {"start":4.0,"duration":2.0,"text":"Below","position":{"kind":"below"},"style":{"background":"#111111","foreground":"#eeeeee","font_scale":1.0,"corner_radius":1.0},"transition":{"kind":"fade","seconds":0.5}}
    ]"##;

    fn recording_with_annotations() -> Recording {
        let mut recording = recording(Vec::new());
        recording.annotations =
            serde_json::from_str(ANNOTATIONS_JSON).expect("the contract JSON parses");
        recording
    }

    /// The text annotation at `index` of `recording`, to change it.
    fn text_note(recording: &mut Recording, index: usize) -> &mut TextAnnotation {
        match &mut recording.annotations[index] {
            Annotation::Text(note) => note,
            Annotation::Highlight(other) => panic!("not a text: {other:?}"),
        }
    }

    #[test]
    fn annotations_serialize_to_the_contract_json() {
        let recording = recording_with_annotations();
        let value = serde_json::to_value(&recording).expect("serializes");
        let expected: serde_json::Value =
            serde_json::from_str(ANNOTATIONS_JSON).expect("valid json");
        assert_eq!(value["annotations"], expected);
    }

    #[test]
    fn a_text_annotation_that_does_not_parse_names_the_missing_key() {
        for key in ["text", "position", "style", "transition"] {
            let mut value: serde_json::Value =
                serde_json::from_str(ANNOTATIONS_JSON).expect("valid json");
            value[1].as_object_mut().expect("an object").remove(key);
            let error = serde_json::from_value::<Vec<Annotation>>(value)
                .expect_err("a refused annotation")
                .to_string();
            assert_eq!(error, format!("missing field `{key}`"));
        }
    }

    /// The JSON that the `nle` editor writes for one highlight of each kind.
    const HIGHLIGHTS_JSON: &str = r##"[
        {"start":1.0,"duration":2.0,"highlight":{"kind":"rows","first_row":5,"last_row":10},"transition":{"kind":"instant"}},
        {"start":4.0,"duration":2.0,"highlight":{"kind":"box","first_row":2,"last_row":6,"first_column":4,"last_column":30,"color":"#ff5555"},"transition":{"kind":"fade","seconds":0.5}},
        {"start":7.0,"duration":2.0,"highlight":{"kind":"arrow","row":3,"column":12,"direction":"left","color":"#ffd75f"},"transition":{"kind":"instant"}}
    ]"##;

    #[test]
    fn highlights_parse_from_the_contract_json_and_serialize_back() {
        let expected: serde_json::Value =
            serde_json::from_str(HIGHLIGHTS_JSON).expect("valid json");
        let parsed = serde_json::from_value::<Vec<Annotation>>(expected.clone());
        let written = parsed.map(|notes| serde_json::to_value(notes).expect("serializes"));
        assert_eq!(written.map_err(|error| error.to_string()), Ok(expected));
    }

    #[test]
    fn a_recording_with_no_annotation_has_no_annotations_key() {
        let json = serde_json::to_string(&recording(Vec::new())).expect("serializes");
        assert!(!json.contains("annotations"));
        let loaded: Recording = serde_json::from_str(&json).expect("loads");
        assert!(loaded.annotations.is_empty());
    }

    /// Run the player of the page of `recording` under the real `node`, then
    /// run `epilogue`. Give the lines that the program prints.
    fn run_node(recording: &Recording, epilogue: &str) -> Vec<String> {
        let html = page(recording, false);
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("player.js");
        let program = format!("{NODE_PRELUDE}\n{}\n{epilogue}", inline_script(&html));
        std::fs::write(&file, program).expect("write the program");

        let output = childenv::fixture_command(node())
            .arg(&file)
            .output()
            .expect("run node");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "node failed: {stderr}");

        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// Run the player of the page of `recording` under the real `node`. Give
    /// each marker that it built, and where the player stands after a click on
    /// the second marker.
    fn run_player(recording: &Recording) -> (Vec<serde_json::Value>, String) {
        let mut lines = run_node(recording, NODE_EPILOGUE).into_iter();
        let markers: serde_json::Value =
            serde_json::from_str(&lines.next().expect("marker line")).expect("marker json");
        let markers = markers.as_array().expect("marker array").clone();
        let paused_at = lines.next().expect("position line");
        (markers, paused_at)
    }

    #[test]
    fn the_player_builds_one_marker_for_each_chapter_under_node() {
        let (markers, paused_at) = run_player(&recording(vec![
            chapter(2.5, "Setup"),
            chapter(5.0, "Build"),
        ]));
        assert_eq!(markers.len(), 2);
        let lefts: Vec<&str> = markers.iter().filter_map(|m| m["left"].as_str()).collect();
        assert_eq!(lefts, vec!["25%", "50%"]);
        let titles: Vec<&str> = markers.iter().filter_map(|m| m["title"].as_str()).collect();
        assert_eq!(titles, vec!["Setup (0:02)", "Build (0:05)"]);
        let aria: Vec<&str> = markers
            .iter()
            .filter_map(|m| m["ariaLabel"].as_str())
            .collect();
        assert_eq!(aria, titles);
        assert!(markers.iter().all(|m| m["type"] == "button"));
        assert!(markers.iter().all(|m| m["className"] == "chapter-marker"));
        assert_eq!(paused_at, "5");
    }

    #[test]
    fn the_player_makes_no_marker_for_a_chapter_outside_the_recording() {
        // JSON has no NaN, thus the time of the chapter "nan" is null in the page.
        let (markers, paused_at) = run_player(&recording(vec![
            chapter(-1.0, "before"),
            chapter(2.5, "Setup"),
            chapter(f64::NAN, "nan"),
            chapter(5.0, "Build"),
            chapter(15.0, "after"),
        ]));
        let titles: Vec<&str> = markers.iter().filter_map(|m| m["title"].as_str()).collect();
        assert_eq!(titles, vec!["Setup (0:02)", "Build (0:05)"]);
        assert_eq!(paused_at, "5");
    }

    #[test]
    fn a_page_of_a_recording_with_no_annotation_holds_no_annotation_code() {
        let html = page(&recording(Vec::new()), false);
        assert!(!html.contains("AnnotationLayer"));
        assert!(!html.contains("annotation-band"));
        assert!(!html.contains("annotationOpacity"));
    }

    #[test]
    fn a_page_embeds_the_annotations_in_its_recording_data() {
        let html = page(&recording_with_annotations(), false);
        assert!(
            html.contains(r#""annotations":[{"start":1.5,"#),
            "no annotations key"
        );
        assert!(html.contains("AnnotationLayer"));
    }

    #[test]
    fn a_compressed_page_embeds_the_annotations_too() {
        let html = page(&recording_with_annotations(), true);
        let (_, after) = html.split_once("atob('").expect("atob call");
        let (encoded, _) = after.split_once("')").expect("end of base64");
        let packed = general_purpose::STANDARD
            .decode(encoded)
            .expect("valid base64");
        let mut json = String::new();
        flate2::read::GzDecoder::new(packed.as_slice())
            .read_to_string(&mut json)
            .expect("valid gzip");
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");
        let expected: serde_json::Value =
            serde_json::from_str(ANNOTATIONS_JSON).expect("valid json");
        assert_eq!(value["annotations"], expected);
    }

    /// Print the shape of the page, the look of each annotation element, and
    /// the opacity and the visibility of each one at several times.
    ///
    /// The elements are, in the order of the printed arrays: the band above,
    /// the layer of the overlay texts, and the band below.
    const ANNOTATION_EPILOGUE: &str = r#"
const host = document.getElementById('terminal');
const container = host.parentNode;
const bands = container.children;
const above = bands.length === 3 ? bands[0].children : [];
const below = bands.length === 3 ? bands[2].children : [];
const overlay = terminalLayer('annotation-overlay').children;
const elements = [above[0], overlay[0], below[0]];
const read = (key) => elements.map((e) => (e ? e.style[key] : null));
const rows = [0, 1, 1.625, 2, 4.25, 4.375, 5, 5.75, 6, 7].map((time) => {
    player.seekTo(time);
    return { time, opacity: read('opacity'), visibility: read('visibility') };
});
console.log(JSON.stringify({
    container: bands.map((c) => c.className),
    host: host.children.map((c) => c.className),
    classes: elements.map((e) => (e ? e.className : null)),
    left: read('left'),
    top: read('top'),
    fontSize: read('fontSize'),
    borderRadius: read('borderRadius'),
    backgroundColor: read('backgroundColor'),
    color: read('color'),
    text: elements.map((e) => (e ? e.textContent : null)),
    rows,
}));
"#;

    #[test]
    fn the_player_places_and_fades_the_annotations_under_node() {
        let mut recording = recording_with_annotations();
        // The order of the contract JSON: overlay, above, below.
        text_note(&mut recording, 0).text = LABEL_CAFE.to_string();
        text_note(&mut recording, 1).text = LABEL_SCRIPT_END.to_string();
        text_note(&mut recording, 2).text = LABEL_JAPANESE.to_string();
        let lines = run_node(&recording, ANNOTATION_EPILOGUE);
        let seen: serde_json::Value = serde_json::from_str(&lines[0]).expect("json line");

        assert_eq!(
            seen["container"],
            serde_json::json!(["annotation-band", "", "annotation-band"])
        );
        assert_eq!(seen["host"], serde_json::json!(["annotation-overlay"]));
        assert_eq!(seen["classes"], serde_json::json!(vec!["annotation"; 3]));
        // The cell is 10 by 20 pixels: column 10 is 100 px, row 2 is 40 px.
        assert_eq!(seen["left"], serde_json::json!([null, "100px", null]));
        assert_eq!(seen["top"], serde_json::json!([null, "40px", null]));
        assert_eq!(
            seen["fontSize"],
            serde_json::json!(["28px", "14px", "14px"])
        );
        assert_eq!(
            seen["borderRadius"],
            serde_json::json!(["0em", "0.5em", "1em"])
        );
        assert_eq!(
            seen["backgroundColor"],
            serde_json::json!(["#000000", "#ffd75f", "#111111"])
        );
        assert_eq!(
            seen["color"],
            serde_json::json!(["#ffffff", "#1e1e1e", "#eeeeee"])
        );
        assert_eq!(
            seen["text"],
            serde_json::json!([LABEL_SCRIPT_END, LABEL_CAFE, LABEL_JAPANESE])
        );

        // Time, then the opacity of the above, overlay, and below elements.
        let expected: [(f64, [&str; 3]); 10] = [
            (0.0, ["1", "0", "0"]),
            (1.0, ["1", "0", "0"]),
            (1.625, ["1", "0.5", "0"]),
            (2.0, ["0", "1", "0"]),
            (4.25, ["0", "1", "0.5"]),
            (4.375, ["0", "0.5", "0.75"]),
            (5.0, ["0", "0", "1"]),
            (5.75, ["0", "0", "0.5"]),
            (6.0, ["0", "0", "0"]),
            (7.0, ["0", "0", "0"]),
        ];
        let rows = seen["rows"].as_array().expect("rows");
        assert_eq!(rows.len(), expected.len());
        for (row, (time, opacity)) in rows.iter().zip(expected) {
            assert_eq!(row["time"], time, "time");
            assert_eq!(row["opacity"], serde_json::json!(opacity), "time {time}");
            let visibility: Vec<&str> = opacity
                .iter()
                .map(|value| if *value == "0" { "hidden" } else { "visible" })
                .collect();
            assert_eq!(
                row["visibility"],
                serde_json::json!(visibility),
                "time {time}"
            );
        }
    }

    /// A recording with the `highlights`, a JSON list, as its annotations.
    fn recording_with_highlights(highlights: &str) -> Recording {
        let mut recording = recording(Vec::new());
        recording.annotations = serde_json::from_str(highlights).expect("the JSON parses");
        recording
    }

    /// Print the class and the style of each element of the highlight layer.
    const HIGHLIGHT_EPILOGUE: &str = r#"
for (const { className, style } of terminalLayer('highlight-overlay').children) {
    console.log(JSON.stringify({ className, ...style }));
}
"#;

    /// The class and the style of each element that the page of `recording`
    /// puts into the highlight layer.
    fn highlight_elements(recording: &Recording) -> Vec<serde_json::Value> {
        run_node(recording, HIGHLIGHT_EPILOGUE)
            .iter()
            .map(|line| serde_json::from_str(line).expect("json line"))
            .collect()
    }

    #[test]
    fn the_player_draws_each_highlight_over_its_region_under_node() {
        let elements = highlight_elements(&recording_with_highlights(HIGHLIGHTS_JSON));
        // The cell is 10 by 20 pixels, and the screen is 800 by 480 pixels.
        let hidden = serde_json::json!({"opacity": "0", "visibility": "hidden"});
        let mut expected = [
            // Rows 5 to 10 are from 100 px to 220 px.
            serde_json::json!({
                "className": "highlight highlight-rows",
                "left": "0px", "top": "0px", "width": "800px", "height": "480px",
                "background": "linear-gradient(rgba(0, 0, 0, 0.6) 100px, transparent 100px, \
                               transparent 220px, rgba(0, 0, 0, 0.6) 220px)",
            }),
            // The border of 2 px is around rows 2 to 6 and columns 4 to 30.
            serde_json::json!({
                "className": "highlight highlight-box",
                "left": "38px", "top": "38px", "width": "274px", "height": "104px",
                "border": "2px solid #ff5555",
            }),
            // The tip is on the middle of the right edge of row 3, column 12.
            // The turn around the tip puts the arrow to the right of the cell.
            serde_json::json!({
                "className": "highlight highlight-arrow",
                "left": "70px", "top": "60px", "width": "60px", "height": "20px",
                "backgroundColor": "#ffd75f", "transform": "rotate(180deg)",
            }),
        ];
        for value in &mut expected {
            let keys = hidden.as_object().expect("an object").clone();
            value.as_object_mut().expect("an object").extend(keys);
        }
        assert_eq!(elements, expected);
    }

    /// The JSON of an annotation from 1 s for 2 s that shows `highlight`.
    fn highlight_json(highlight: &serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "start": 1.0, "duration": 2.0, "highlight": highlight,
            "transition": {"kind": "fade", "seconds": 5.0},
        })
    }

    #[test]
    fn the_tip_of_an_arrow_touches_the_edge_of_its_cell_under_node() {
        // The cell of row 3 and column 12 is from 120 px to 130 px, and from
        // 60 px to 80 px. The tip is 60 px to the right of `left`, and 10 px
        // below `top`. The arrow turns around it.
        for (direction, left, top, transform) in [
            ("up", "65px", "70px", "rotate(270deg)"),
            ("down", "65px", "50px", "rotate(90deg)"),
            ("left", "70px", "60px", "rotate(180deg)"),
            ("right", "60px", "60px", "rotate(0deg)"),
        ] {
            let arrow = serde_json::json!({
                "kind": "arrow", "row": 3, "column": 12, "direction": direction,
                "color": "#ffd75f",
            });
            let list = serde_json::json!([highlight_json(&arrow)]).to_string();
            let [element] = &highlight_elements(&recording_with_highlights(&list))[..] else {
                panic!("{direction}: not one element")
            };
            assert_eq!(element["left"], left, "{direction}");
            assert_eq!(element["top"], top, "{direction}");
            assert_eq!(element["transform"], transform, "{direction}");
        }
    }

    #[test]
    fn a_region_outside_the_screen_gets_the_last_row_and_the_last_column_under_node() {
        // The screen has 24 rows and 80 columns. `beta` does not check a region,
        // thus the last box ends before its start, and it gets its first cell.
        let boxed = |first_row, last_row, first_column, last_column| {
            serde_json::json!({
                "kind": "box", "first_row": first_row, "last_row": last_row,
                "first_column": first_column, "last_column": last_column, "color": "#ff5555",
            })
        };
        for (region, left, top, width, height) in [
            (boxed(22, 99, 78, 999), "778px", "438px", "24px", "44px"),
            (boxed(50, 60, 100, 200), "788px", "458px", "14px", "24px"),
            (boxed(9, 2, 8, 3), "78px", "178px", "14px", "24px"),
        ] {
            let list = serde_json::json!([highlight_json(&region)]).to_string();
            let [element] = &highlight_elements(&recording_with_highlights(&list))[..] else {
                panic!("{region}: not one element")
            };
            let seen = ["left", "top", "width", "height"].map(|key| element[key].clone());
            assert_eq!(seen, [left, top, width, height], "{region}");
        }
    }

    #[test]
    fn a_highlight_shows_only_at_its_time_and_a_resize_moves_it_under_node() {
        let rows = serde_json::json!({"kind": "rows", "first_row": 5, "last_row": 10});
        let list = serde_json::json!([highlight_json(&rows)]).to_string();
        // The fade of 5 s lasts half the highlight, 1 s, thus 2 s has full opacity.
        let epilogue = r#"
const [element = makeElement('div')] = terminalLayer('highlight-overlay').children;
const { style } = element;
for (const time of [0.5, 1.5, 2, 2.5, 3]) {
    player.seekTo(time);
    console.log(`${style.opacity} ${style.visibility}`);
}
viewport.width = 400;
window.listeners.resize();
console.log(style.background);
"#;
        let lines = run_node(&recording_with_highlights(&list), epilogue);
        assert_eq!(
            lines,
            [
                "0 hidden",
                "0.5 visible",
                "1 visible",
                "0.5 visible",
                "0 hidden",
                "linear-gradient(rgba(0, 0, 0, 0.6) 50px, transparent 50px, \
                 transparent 110px, rgba(0, 0, 0, 0.6) 110px)",
            ]
        );
    }

    #[test]
    fn an_annotated_page_keeps_the_size_of_the_recording_under_node() {
        // The page has room for 136 columns and 31 rows.
        let epilogue = r#"
const size = () => `${player.terminal.cols} ${player.terminal.rows} ${player.terminal.options.fontSize}`;
console.log(size());
window.listeners.resize();
console.log(size());
"#;
        let lines = run_node(&recording_with_annotations(), epilogue);
        assert_eq!(lines, vec!["80 24 14", "80 24 14"]);
    }

    #[test]
    fn a_recording_that_is_wider_than_the_page_gets_a_smaller_font_under_node() {
        // An overlay text, a text above the terminal, and a box.
        let notes: Vec<serde_json::Value> =
            serde_json::from_str(ANNOTATIONS_JSON).expect("valid json");
        let highlights: Vec<serde_json::Value> =
            serde_json::from_str(HIGHLIGHTS_JSON).expect("valid json");
        let list = serde_json::json!([notes[0], notes[1], highlights[1]]).to_string();
        let epilogue = r#"
const host = document.getElementById('terminal');
const [box = makeElement('div')] = terminalLayer('highlight-overlay').children;
const [text] = terminalLayer('annotation-overlay').children.filter((e) => e.className === 'annotation');
const [bandText] = host.parentNode.children[0].children;
for (const width of [400, 1360]) {
    viewport.width = width;
    window.listeners.resize();
    const screen = player.terminal.element.querySelector('.xterm-screen');
    console.log(JSON.stringify({
        grid: [player.terminal.cols, player.terminal.rows],
        font: player.terminal.options.fontSize,
        cell: [screen.offsetWidth / player.terminal.cols, screen.offsetHeight / player.terminal.rows],
        text: [text.style.left, text.style.top, text.style.fontSize],
        bandFont: bandText.style.fontSize,
        box: [box.style.left, box.style.top, box.style.width, box.style.height],
    }));
}
"#;
        let seen: Vec<serde_json::Value> = run_node(&recording_with_highlights(&list), epilogue)
            .iter()
            .map(|line| serde_json::from_str(line).expect("json line"))
            .collect();
        assert_eq!(
            seen,
            [
                serde_json::json!({
                    "grid": [80, 24], "font": 7, "cell": [5, 10],
                    "text": ["50px", "20px", "7px"], "bandFont": "14px",
                    "box": ["18px", "18px", "139px", "54px"],
                }),
                serde_json::json!({
                    "grid": [80, 24], "font": 14, "cell": [10, 20],
                    "text": ["100px", "40px", "14px"], "bandFont": "28px",
                    "box": ["38px", "38px", "274px", "104px"],
                }),
            ]
        );
    }

    #[test]
    fn the_font_gets_smaller_until_the_recording_fits_under_node() {
        // A browser can round the width of a cell to a whole pixel. The first
        // estimate for 460 px is then too large: 8.5 gives a cell of 7 px. A page
        // with no room gets the smallest font.
        let epilogue = r#"
const exact = cellSize;
cellSize = (options) => ({ ...exact(options), width: Math.ceil(exact(options).width) });
for (const width of [460, 0]) {
    viewport.width = width;
    window.listeners.resize();
    console.log(`${player.terminal.cols} ${player.terminal.options.fontSize}`);
}
"#;
        let lines = run_node(&recording_with_annotations(), epilogue);
        assert_eq!(lines, vec!["80 7", "80 0.5"]);
    }

    #[test]
    fn each_layer_and_each_band_have_the_width_of_the_screen_under_node() {
        let mut recording = recording_with_annotations();
        let highlights = recording_with_highlights(HIGHLIGHTS_JSON).annotations;
        recording.annotations.extend(highlights);
        let epilogue = r#"
const host = document.getElementById('terminal');
const [above, , below] = host.parentNode.children;
const layers = ['highlight-overlay', 'annotation-overlay'].map(terminalLayer);
const widths = () => [above, ...layers, below].map((e) => e.style.width).join(' ');
console.log(widths());
viewport.width = 400;
window.listeners.resize();
console.log(widths());
"#;
        let lines = run_node(&recording, epilogue);
        assert_eq!(
            lines,
            ["800px 800px 800px 800px", "400px 400px 400px 400px"]
        );
    }

    /// The declarations of the last CSS rule of `selector` in the styles of `page`.
    fn css_rule<'a>(page: &'a str, selector: &str) -> &'a str {
        let (styles, _) = page.split_once("</style>").expect("the page has styles");
        let (_, after) = styles
            .rsplit_once(&format!("{selector} {{"))
            .expect("the selector has a rule");
        let (declarations, _) = after.split_once('}').expect("the rule ends");
        declarations
    }

    /// The `z-index` in the last CSS rule of `selector` in the styles of `page`.
    fn z_index(page: &str, selector: &str) -> u32 {
        css_rule(page, selector)
            .split(';')
            .find_map(|declaration| declaration.trim().strip_prefix("z-index:"))
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or_else(|| panic!("the rule of {selector} has no z-index"))
    }

    #[test]
    fn the_box_of_an_annotated_terminal_gets_the_height_of_the_recording() {
        let html = page(&recording_with_annotations(), false);
        let rule = css_rule(&html, "#terminal");
        assert!(rule.contains("height: auto;"), "{rule}");
    }

    #[test]
    fn an_annotation_with_a_highlight_and_a_text_does_not_parse() {
        let mut value: serde_json::Value =
            serde_json::from_str(HIGHLIGHTS_JSON).expect("valid json");
        value[0]["text"] = serde_json::json!("Look here");
        let error = serde_json::from_value::<Vec<Annotation>>(value).expect_err("a refused list");
        assert_eq!(
            error.to_string(),
            "an annotation cannot hold a `text` and a `highlight`: make two annotations"
        );
    }

    #[test]
    fn a_text_of_a_band_goes_over_the_highlights_and_under_an_overlay_text() {
        let html = page(&recording_with_annotations(), false);
        let highlights = z_index(&html, ".highlight-overlay");
        let band = z_index(&html, ".annotation-band");
        let overlay = z_index(&html, ".annotation-overlay");
        assert!(
            highlights < band && band < overlay,
            "highlights {highlights}, band {band}, overlay {overlay}"
        );
        // `z-index` has no effect on an element with no position.
        let rule = css_rule(&html, ".annotation-band");
        assert!(rule.contains("position: relative;"), "{rule}");
    }

    #[test]
    fn the_highlights_and_the_overlay_texts_each_go_into_a_layer_under_node() {
        // In the order of the start: an overlay text, an arrow, a row range, a
        // box, a text above, and a text below.
        let notes: Vec<serde_json::Value> =
            serde_json::from_str(ANNOTATIONS_JSON).expect("valid json");
        let highlights: Vec<serde_json::Value> =
            serde_json::from_str(HIGHLIGHTS_JSON).expect("valid json");
        let [rows, boxed, arrow] = &highlights[..] else {
            panic!("one highlight of each kind: {highlights:?}")
        };
        let list =
            serde_json::json!([notes[0], arrow, rows, boxed, notes[1], notes[2]]).to_string();
        let epilogue = r#"
const classes = (name) => terminalLayer(name).children.map((e) => e.className);
const texts = terminalLayer('annotation-overlay').children.map((e) => e.textContent);
console.log(JSON.stringify([classes('highlight-overlay'), classes('annotation-overlay'), texts]));
"#;
        let lines = run_node(&recording_with_highlights(&list), epilogue);
        let seen: serde_json::Value = serde_json::from_str(&lines[0]).expect("json line");
        // In the highlight layer, the row range is first, thus it is under the others.
        assert_eq!(
            seen,
            serde_json::json!([
                [
                    "highlight highlight-rows",
                    "highlight highlight-arrow",
                    "highlight highlight-box"
                ],
                ["annotation"],
                ["Watch the error on line 3"],
            ])
        );
    }

    #[test]
    fn a_fade_longer_than_half_the_annotation_reaches_full_opacity_under_node() {
        let mut recording = recording_with_annotations();
        // The overlay annotation lasts 1 s, from 1 s to 2 s, with a fade of 5 s.
        recording.annotations.truncate(1);
        text_note(&mut recording, 0).start = 1.0;
        text_note(&mut recording, 0).duration = 1.0;
        text_note(&mut recording, 0).transition = AnnotationTransition::Fade { seconds: 5.0 };
        let epilogue = r#"
const [element] = terminalLayer('annotation-overlay').children;
for (const time of [1.25, 1.5, 1.75]) {
    player.seekTo(time);
    console.log(element.style.opacity);
}
"#;
        let lines = run_node(&recording, epilogue);
        // Each fade lasts half the annotation, 0.5 s, thus the midpoint is at full opacity.
        assert_eq!(lines, vec!["0.5", "1", "0.5"]);
    }

    #[test]
    fn the_player_keeps_running_until_the_last_annotation_ends_under_node() {
        let mut recording = recording_with_annotations();
        recording.annotations.truncate(1);
        text_note(&mut recording, 0).start = 1.0;
        text_note(&mut recording, 0).duration = 2.0;
        recording.events.push(Event {
            time: 1.0,
            event_type: EventType::Output,
            data: String::from("x"),
        });
        let epilogue = r#"
player.isPlaying = true;
player.startTime = Date.now() - 2000;
player.animate();
console.log(String(player.isPlaying));
player.startTime = Date.now() - 4000;
player.animate();
console.log(String(player.isPlaying));
"#;
        let lines = run_node(&recording, epilogue);
        assert_eq!(lines, vec!["true", "false"]);
    }

    #[test]
    fn the_player_stops_at_the_duration_when_an_annotation_ends_after_it_under_node() {
        let mut recording = recording_with_annotations();
        recording.annotations.truncate(1);
        text_note(&mut recording, 0).start = 1.0;
        text_note(&mut recording, 0).duration = 12.0;
        // The recording lasts 10 s, and the annotation ends at 13 s.
        let epilogue = r#"
player.isPlaying = true;
player.startTime = Date.now() - 9000;
player.animate();
console.log(String(player.isPlaying));
player.startTime = Date.now() - 11000;
player.animate();
console.log(String(player.isPlaying));
"#;
        let lines = run_node(&recording, epilogue);
        assert_eq!(lines, vec!["true", "false"]);
    }

    #[test]
    fn a_pause_keeps_the_time_of_the_pause_under_node() {
        let mut recording = recording_with_annotations();
        recording.duration = 3.0;
        recording.annotations.truncate(1);
        text_note(&mut recording, 0).start = 1.0;
        text_note(&mut recording, 0).duration = 2.0;
        for time in [0.0, 1.0] {
            recording.events.push(Event {
                time,
                event_type: EventType::Output,
                data: String::from("x"),
            });
        }
        // A pause at 2 s, then a Play that runs past the end at 3 s, then one
        // more Play.
        let epilogue = r#"
player.play();
player.startTime = Date.now() - 2000;
player.pause();
console.log(String(Math.floor(player.pausedAt)));
player.play();
player.startTime -= 2000;
player.animate();
console.log(String(Math.floor(player.pausedAt)));
player.play();
console.log(String(player.isPlaying));
"#;
        let lines = run_node(&recording, epilogue);
        assert_eq!(lines, vec!["2", "4", "false"]);
    }

    /// A recording of 10 s whose one event at 9 s keeps the player running.
    fn recording_that_runs_to_nine_seconds() -> Recording {
        let mut recording = recording(Vec::new());
        recording.events.push(Event {
            time: 9.0,
            event_type: EventType::Output,
            data: String::from("x"),
        });
        recording
    }

    #[test]
    fn a_pause_and_a_play_keep_the_time_at_each_speed_under_node() {
        // At each speed: a pause at 4 s, a Play, then a jump to 5 s during play.
        let epilogue = r#"
for (const speed of ['2', '0.5']) {
    player.restart();
    player.speedSelect.listeners.change({ target: { value: speed } });
    player.play();
    player.startTime = Date.now() - 4000 / player.playbackSpeed;
    player.pause();
    player.play();
    console.log(`${speed} ${Math.floor(player.getCurrentTime())}`);
    player.seekTo(5);
    console.log(`${speed} ${Math.floor(player.getCurrentTime())}`);
    player.pause();
}
"#;
        let lines = run_node(&recording_that_runs_to_nine_seconds(), epilogue);
        assert_eq!(lines, vec!["2 4", "2 5", "0.5 4", "0.5 5"]);
    }

    #[test]
    fn a_change_of_speed_during_play_keeps_the_time_under_node() {
        // Play for 4 s at 1x, then change the speed two times.
        let epilogue = r#"
player.play();
player.startTime = Date.now() - 4000;
for (const speed of ['2', '0.5']) {
    player.speedSelect.listeners.change({ target: { value: speed } });
    console.log(`${speed} ${Math.floor(player.getCurrentTime())}`);
}
"#;
        let lines = run_node(&recording_that_runs_to_nine_seconds(), epilogue);
        assert_eq!(lines, vec!["2 4", "0.5 4"]);
    }

    /// A recording with the `zooms`, a JSON list, in the form of its file.
    fn recording_with_zooms(zooms: &serde_json::Value) -> Recording {
        let mut file = serde_json::to_value(recording(Vec::new())).expect("serializes");
        file["zooms"] = zooms.clone();
        serde_json::from_value(file).expect("the recording loads")
    }

    /// The JSON that the `nle` editor writes for a zoom from 1 s for 4 s, with a
    /// transition of 1 s, into rows 6 to 11 and columns 20 to 39.
    ///
    /// The cell is 10 by 20 pixels, and the screen is 800 by 480 pixels. At the
    /// level 2, the center of the region, 300 by 180 px, goes to the center of
    /// the view, thus the screen moves by -200 px and -120 px.
    fn zoom_json() -> serde_json::Value {
        serde_json::json!({
            "start": 1.0, "duration": 4.0, "level": 2.0,
            "region": {"first_row": 6, "last_row": 11, "first_column": 20, "last_column": 39},
            "transition_duration": 1.0,
        })
    }

    /// `zoom_json` with the keys of `changes` in place of its own.
    fn zoom_with(changes: &serde_json::Value) -> serde_json::Value {
        let mut zoom = zoom_json();
        let changes = changes.as_object().expect("an object").clone();
        zoom.as_object_mut().expect("an object").extend(changes);
        zoom
    }

    /// The functions that the epilogues of the zoom tests share.
    const ZOOM_PRELUDE: &str = r#"
const host = document.getElementById('terminal');
const dims = () => terminalLayer('zoom-overlay').children;
const numbers = (text) => (String(text).match(/-?\d+(\.\d+)?(e-?\d+)?/g) || []).map(Number);
"#;

    /// The lines that the page of `zooms` prints after `epilogue`.
    fn run_zooms(zooms: &serde_json::Value, epilogue: &str) -> Vec<String> {
        run_node(
            &recording_with_zooms(zooms),
            &format!("{ZOOM_PRELUDE}{epilogue}"),
        )
    }

    #[test]
    fn a_page_embeds_the_zooms_in_its_recording_data() {
        let zooms = serde_json::json!([zoom_json()]);
        let html = page(&recording_with_zooms(&zooms), false);
        let (_, after) = html
            .split_once("const recording = ")
            .expect("the recording data");
        let (json, _) = after
            .split_once(";\n")
            .expect("the end of the recording data");
        let value: serde_json::Value = serde_json::from_str(json).expect("valid json");
        assert_eq!(value["zooms"], zooms);
    }

    #[test]
    fn a_page_of_a_recording_with_no_zoom_holds_no_zoom_code() {
        for recording in [recording(Vec::new()), recording_with_annotations()] {
            let html = page(&recording, false);
            for code in ["ZoomLayer", "zoomProgress", "zoom-overlay"] {
                assert!(!html.contains(code), "{code}");
            }
        }
    }

    #[test]
    fn a_page_with_a_zoom_and_no_annotation_holds_no_annotation_code() {
        let html = page(
            &recording_with_zooms(&serde_json::json!([zoom_json()])),
            false,
        );
        assert!(html.contains("ZoomLayer"));
        assert!(!html.contains("AnnotationLayer"));
        assert!(!html.contains("annotation-band"));
        assert!(!html.contains("annotationOpacity"));
    }

    #[test]
    fn the_view_moves_into_the_region_and_back_under_node() {
        let epilogue = r#"
for (const time of [0.5, 1, 1.25, 1.5, 2, 3, 4, 4.5, 5]) {
    player.seekTo(time);
    const [dim = makeElement('div')] = dims();
    console.log(`${time} ${host.style.transform} | ${dim.style.opacity} ${dim.style.visibility}`);
}
"#;
        let lines = run_zooms(&serde_json::json!([zoom_json()]), epilogue);
        // At a quarter of the transition, the ease is at 0.15625 of the way.
        assert_eq!(
            lines,
            [
                "0.5 none | 0 hidden",
                "1 none | 0 hidden",
                "1.25 translate(-31.25px, -18.75px) scale(1.15625) | 0.15625 visible",
                "1.5 translate(-100px, -60px) scale(1.5) | 0.5 visible",
                "2 translate(-200px, -120px) scale(2) | 1 visible",
                "3 translate(-200px, -120px) scale(2) | 1 visible",
                "4 translate(-200px, -120px) scale(2) | 1 visible",
                "4.5 translate(-100px, -60px) scale(1.5) | 0.5 visible",
                "5 none | 0 hidden",
            ]
        );
    }

    #[test]
    fn the_view_shows_exactly_the_area_of_the_screen_during_a_zoom_under_node() {
        // The clip is before the transform. Thus the transform of each corner of
        // the clip must give a corner of the screen.
        let epilogue = r#"
for (const time of [0.5, 1.25, 1.5, 3, 4.75, 5]) {
    player.seekTo(time);
    const [x, y, scale] = numbers(host.style.transform);
    const corners = numbers(host.style.clipPath).map((value, index) =>
        Math.round((value * scale + (index % 2 ? y : x)) * 1000) / 1000);
    console.log(`${time} ${corners.join(' ') || host.style.clipPath}`);
}
"#;
        let lines = run_zooms(&serde_json::json!([zoom_json()]), epilogue);
        let screen = "0 0 800 0 800 480 0 480";
        assert_eq!(
            lines,
            [
                "0.5 none".to_owned(),
                format!("1.25 {screen}"),
                format!("1.5 {screen}"),
                format!("3 {screen}"),
                format!("4.75 {screen}"),
                "5 none".to_owned(),
            ]
        );
    }

    #[test]
    fn the_terminal_gets_the_pointer_only_at_the_full_screen_under_node() {
        // xterm.js finds the cell of the pointer with the cell size before the
        // transform. Thus a scaled terminal gets no pointer.
        let epilogue = r#"
for (const time of [0.5, 1.5, 3, 5]) {
    player.seekTo(time);
    console.log(`${time} ${host.style.pointerEvents}`);
}
"#;
        assert_eq!(
            run_zooms(&serde_json::json!([zoom_json()]), epilogue),
            ["0.5 auto", "1.5 none", "3 none", "5 auto"]
        );
        // A zoom of level 1 does not scale the terminal.
        let unscaled = zoom_with(&serde_json::json!({"level": 1.0}));
        assert_eq!(
            run_zooms(&serde_json::json!([unscaled]), epilogue),
            ["0.5 auto", "1.5 auto", "3 auto", "5 auto"]
        );
    }

    #[test]
    fn the_container_cuts_its_content_only_while_the_view_is_in_a_region_under_node() {
        // A highlight can extend outside the container, and the full screen must
        // show it.
        let epilogue = r#"
for (const time of [0.5, 1.5, 3, 5]) {
    player.seekTo(time);
    console.log(`${time} ${host.parentNode.style.overflow}`);
}
"#;
        assert_eq!(
            run_zooms(&serde_json::json!([zoom_json()]), epilogue),
            ["0.5 visible", "1.5 clip", "3 clip", "5 visible"]
        );
    }

    #[test]
    fn a_zoom_dims_each_cell_outside_its_region_under_node() {
        let epilogue = r#"
const overlay = terminalLayer('zoom-overlay');
console.log(overlay.style.width);
for (const { className, style } of dims()) {
    const { left, top, width, height, boxShadow } = style;
    console.log(JSON.stringify([className, left, top, width, height, boxShadow]));
}
"#;
        let lines = run_zooms(&serde_json::json!([zoom_json()]), epilogue);
        // The shadow is as wide as the width and the height of the screen
        // together, thus it covers the screen from each region.
        assert_eq!(
            lines,
            [
                "800px",
                r#"["zoom-dim","200px","120px","200px","120px","0 0 0 1280px rgba(0, 0, 0, 0.6)"]"#,
            ]
        );
    }

    /// Print the transform of the screen when the zoom is at its full level.
    const FULL_LEVEL_EPILOGUE: &str = r#"
player.seekTo(3);
console.log(`${host.style.transform} | ${dims().map((dim) => dim.style.opacity).join(' ')}`);
"#;

    #[test]
    fn the_target_of_a_zoom_obeys_its_level_its_region_and_the_edges_under_node() {
        let region = |first_row: u16, last_row: u16, first_column: u16, last_column: u16| {
            serde_json::json!({
                "first_row": first_row, "last_row": last_row,
                "first_column": first_column, "last_column": last_column,
            })
        };
        for (case, changes, expected) in [
            (
                "a region in the top left corner keeps the edges of the screen",
                serde_json::json!({"region": region(0, 1, 0, 3)}),
                "translate(0px, 0px) scale(2) | 1",
            ),
            (
                "a region in the bottom right corner keeps the edges of the screen",
                serde_json::json!({"region": region(22, 23, 76, 79)}),
                "translate(-800px, -480px) scale(2) | 1",
            ),
            (
                "a region that is too wide for the level gets the scale that fits it",
                serde_json::json!({"level": 8.0, "region": region(10, 15, 0, 63)}),
                "translate(0px, -85px) scale(1.25) | 1",
            ),
            (
                "a region that is too high for the level gets the scale that fits it",
                serde_json::json!({"level": 8.0, "region": region(0, 15, 20, 39)}),
                "translate(-50px, 0px) scale(1.5) | 1",
            ),
            (
                "a region outside the screen becomes the last cell",
                serde_json::json!({"region": region(50, 60, 100, 200)}),
                "translate(-800px, -480px) scale(2) | 1",
            ),
            (
                "a region that ends before its start gets its first cell",
                serde_json::json!({"region": region(11, 2, 40, 3)}),
                "translate(-410px, -220px) scale(2) | 1",
            ),
            (
                "a level of 1 only dims",
                serde_json::json!({"level": 1.0}),
                "none | 1",
            ),
            (
                "a level below 1 becomes 1",
                serde_json::json!({"level": 0.5}),
                "none | 1",
            ),
            (
                "a level above 8 becomes 8",
                serde_json::json!({"level": 20.0, "region": region(0, 0, 0, 0)}),
                "translate(0px, 0px) scale(8) | 1",
            ),
        ] {
            let zooms = serde_json::json!([zoom_with(&changes)]);
            assert_eq!(run_zooms(&zooms, FULL_LEVEL_EPILOGUE), [expected], "{case}");
        }
    }

    #[test]
    fn a_transition_lasts_at_most_half_the_zoom_and_0_s_gives_a_jump_under_node() {
        let epilogue = r#"
for (const time of [1, 2, 3, 4, 4.5]) {
    player.seekTo(time);
    console.log(`${time} ${dims().map((dim) => dim.style.opacity).join(' ')}`);
}
"#;
        let run = |seconds: f64| {
            let zoom = zoom_with(&serde_json::json!({"transition_duration": seconds}));
            run_zooms(&serde_json::json!([zoom]), epilogue)
        };
        // Half of the 4 s is 2 s, thus 3 s is at the full level.
        assert_eq!(run(9.0), ["1 0", "2 0.5", "3 1", "4 0.5", "4.5 0.15625"]);
        assert_eq!(run(0.0), ["1 1", "2 1", "3 1", "4 1", "4.5 1"]);
    }

    #[test]
    fn a_later_zoom_goes_over_an_earlier_one_with_no_jump_under_node() {
        // The first zoom is from 1 s to 5 s. The second one starts at 3 s, and
        // it is at its full level when the first one ends. The file holds them in
        // the reverse order.
        let second = zoom_with(&serde_json::json!({
            "start": 3.0, "duration": 5.0, "level": 4.0,
            "region": {"first_row": 0, "last_row": 5, "first_column": 0, "last_column": 19},
        }));
        let epilogue = r#"
for (const time of [3, 3.5, 4, 4.5, 6, 7.5]) {
    player.seekTo(time);
    console.log(`${time} ${host.style.transform} | ${dims().map((dim) => dim.style.opacity).join(' ')}`);
}
"#;
        let lines = run_zooms(&serde_json::json!([second, zoom_json()]), epilogue);
        // The opacities are the second zoom, then the first one.
        assert_eq!(
            lines,
            [
                "3 translate(-200px, -120px) scale(2) | 0 1",
                "3.5 translate(-100px, -60px) scale(3) | 0.5 0.5",
                "4 translate(0px, 0px) scale(4) | 1 0",
                "4.5 translate(0px, 0px) scale(4) | 1 0",
                "6 translate(0px, 0px) scale(4) | 1 0",
                "7.5 translate(0px, 0px) scale(2.5) | 0.5 0",
            ]
        );
    }

    #[test]
    fn each_of_three_zooms_shares_the_rest_of_the_later_ones_under_node() {
        let zooms = serde_json::json!([
            zoom_with(&serde_json::json!({"duration": 8.0})),
            zoom_with(&serde_json::json!({"start": 3.0})),
            zoom_with(&serde_json::json!({"start": 3.25, "transition_duration": 0.5})),
        ]);
        let epilogue = r#"
player.seekTo(3.5);
console.log(dims().map((dim) => dim.style.opacity).join(' '));
"#;
        // The latest start is first. At 3.5 s the progress is 0.5, 0.5 and 1. Thus
        // the weights are 0.5, then 0.5 of the rest 0.5, then all of the rest 0.25.
        assert_eq!(run_zooms(&zooms, epilogue), ["0.5 0.25 0.25"]);
    }

    #[test]
    fn of_two_zooms_with_one_start_the_last_one_of_the_file_is_on_top_under_node() {
        let last = zoom_with(&serde_json::json!({
            "region": {"first_row": 0, "last_row": 5, "first_column": 0, "last_column": 19},
        }));
        let epilogue = r#"
player.seekTo(3);
for (const dim of dims()) console.log(`${dim.style.left} ${dim.style.opacity}`);
"#;
        let lines = run_zooms(&serde_json::json!([zoom_json(), last]), epilogue);
        assert_eq!(lines, ["0px 1", "200px 0"]);
    }

    #[test]
    fn a_zoom_with_no_time_shows_nothing_under_node() {
        // JSON has no NaN. A zoom of a file that a person wrote can start below 0.
        let zooms = serde_json::json!([
            zoom_with(&serde_json::json!({"start": -1.0})),
            zoom_with(&serde_json::json!({"duration": 0.0})),
            zoom_json(),
        ]);
        let lines = run_zooms(&zooms, FULL_LEVEL_EPILOGUE);
        assert_eq!(lines, ["translate(-200px, -120px) scale(2) | 1"]);
    }

    #[test]
    fn a_page_with_a_zoom_keeps_the_size_of_the_recording_and_a_resize_moves_the_view_under_node() {
        let epilogue = r#"
const line = () => {
    const { cols, rows, options } = player.terminal;
    const [dim = makeElement('div')] = dims();
    const { left, top, width, height } = dim.style;
    console.log(`${cols} ${rows} ${options.fontSize} | ${host.style.transform} | ${[left, top, width, height].join(' ')}`);
};
player.seekTo(3);
line();
viewport.width = 400;
window.listeners.resize();
line();
"#;
        let lines = run_zooms(&serde_json::json!([zoom_json()]), epilogue);
        assert_eq!(
            lines,
            [
                "80 24 14 | translate(-200px, -120px) scale(2) | 200px 120px 200px 120px",
                "80 24 7 | translate(-100px, -60px) scale(2) | 100px 60px 100px 60px",
            ]
        );
    }

    #[test]
    fn the_player_keeps_running_until_the_last_zoom_ends_under_node() {
        // The zoom ends at 5 s, and then it lasts past the duration of 10 s.
        let epilogue = r#"
player.isPlaying = true;
for (const time of TIMES) {
    player.startTime = Date.now() - time * 1000;
    player.animate();
    console.log(`${time} ${player.isPlaying}`);
}
"#;
        for (duration, times, expected) in [
            (4.0, "[4, 6]", ["4 true", "6 false"]),
            (99.0, "[9, 11]", ["9 true", "11 false"]),
        ] {
            let zoom = zoom_with(&serde_json::json!({"duration": duration}));
            let lines = run_zooms(
                &serde_json::json!([zoom]),
                &epilogue.replace("TIMES", times),
            );
            assert_eq!(lines, expected, "a duration of {duration} s");
        }
    }

    #[test]
    fn the_layers_over_the_terminal_are_in_the_element_that_zooms_under_node() {
        // The transform of `#terminal` moves its children. The bands are beside
        // it, thus they stay.
        let mut recording = recording_with_zooms(&serde_json::json!([zoom_json()]));
        recording.annotations = recording_with_annotations().annotations;
        let highlights = recording_with_highlights(HIGHLIGHTS_JSON).annotations;
        recording.annotations.extend(highlights);
        let epilogue = r#"
const host = document.getElementById('terminal');
console.log(host.children.map((e) => e.className).sort().join(' '));
console.log(host.parentNode.children.map((e) => e.className || 'terminal').join(' '));
"#;
        assert_eq!(
            run_node(&recording, epilogue),
            [
                "annotation-overlay highlight-overlay zoom-overlay",
                "annotation-band terminal annotation-band",
            ]
        );
    }

    #[test]
    fn the_styles_of_a_zoom_put_the_dim_under_the_highlights_and_cut_it_at_the_screen() {
        let mut recording = recording_with_zooms(&serde_json::json!([zoom_json()]));
        recording.annotations = recording_with_annotations().annotations;
        let html = page(&recording, false);
        // The script cuts the container, and only while a transform is active.
        let container = css_rule(&html, ".terminal-container");
        assert!(!container.contains("overflow"), "{container}");
        let terminal = css_rule(&html, "#terminal");
        assert!(terminal.contains("height: auto;"), "{terminal}");
        assert!(terminal.contains("transform-origin: 0 0;"), "{terminal}");
        let dim = z_index(&html, ".zoom-overlay");
        let highlights = z_index(&html, ".highlight-overlay");
        assert!(dim < highlights, "dim {dim}, highlights {highlights}");
        let overlay = css_rule(&html, ".zoom-overlay");
        assert!(overlay.contains("pointer-events: none;"), "{overlay}");
        // The shadow of a dim is larger than the screen. Without this rule, it
        // also covers the controls of the page.
        assert!(overlay.contains("overflow: hidden;"), "{overlay}");
        // The dims of two zooms add up. The default blend multiplies them, and the
        // dim then gets weaker while the view goes from one zoom to the next.
        let dims = css_rule(&html, ".zoom-dim");
        assert!(dims.contains("mix-blend-mode: plus-lighter;"), "{dims}");
    }
}
