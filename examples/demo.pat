"""patui's demo: a window with the widgets, a live plot and a table.

    cd examples && pat run demo.pat
    pat run demo.pat --shot demo.png    # a screenshot after 30 frames, then exit
"""

from std.math import sin, exp
from patui.app import open_window, UiError

def curve(freq: float, damping: float, n: int) -> list[list[float]]:
    """A damped sine sampled n times over [0, 10].

    freq: its frequency.
    damping: its decay rate.
    n: the number of samples.
    returns: [xs, ys].
    """
    var xs: list[float] = []
    var ys: list[float] = []
    for i in range(n):
        var x = 10.0 * float(i) / float(n - 1)
        xs.append(x)
        ys.append(sin(freq * x) * exp(-damping * x))
    return [xs, ys]

def main() throws UiError:
    """Open the window and run until it is closed.

    throws UiError: no window can open.
    """
    var args = argv()
    var shot = ""
    if len(args) >= 2 and args[len(args) - 2] == "--shot":
        shot = args[len(args) - 1]
    var app = open_window("patui demo", 1000, 700)
    var freq = 2.0
    var damping = 0.3
    var samples = 200
    var clicks = 0
    var name = "pat"
    var dark = true
    var mode = 0
    var t = 0.0
    var running = false
    while app.frame():
        app.heading("patui: egui from pat")
        app.label(f"Hello, {name}! The button was clicked {clicks} times.")
        with r = app.row():
            if app.button("Click me"):
                clicks += 1
            if app.button("Reset"):
                clicks = 0
            running = app.checkbox("animate", running)
        if running:
            t += 0.02
            if t > 1.0:
                t = 0.0
            app.request_repaint()
        app.progress(t, f"{int(t * 100.0)} %")
        with w = app.window("Parameters", 620.0, 60.0):
            freq = app.slider("frequency", freq, 0.5, 6.0)
            damping = app.slider("damping", damping, 0.0, 1.0)
            samples = app.slider_int("samples", samples, 10, 1000)
            name = app.text("name", name)
            mode = app.combo("style", ["lines", "points"], mode)
            dark = app.checkbox("a second curve", dark)
        var c = curve(freq, damping, samples)
        with p = app.plot("curve", 280.0):
            if mode == 0:
                p.line("damped sine", c[0], c[1])
            else:
                p.points("damped sine", c[0], c[1])
            if dark:
                var c2 = curve(freq * 0.5, damping * 2.0, samples)
                p.line("slower", c2[0], c2[1])
        var rows: list[list[str]] = []
        for i in range(0, samples, max(1, samples / 8)):
            var x = c[0][i]
            var y = c[1][i]
            rows.append([str(i), str(round(x, 3)), str(round(y, 4))])
        app.table("samples", ["i", "x", "y"], rows, 160.0)
        if shot != "":
            app.request_repaint()
            if app.frames() == 30:
                app.screenshot(shot)
            if app.frames() == 32:
                return
