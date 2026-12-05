"""patui.app: windows and widgets for a pat program, drawn by egui.

The program owns its loop: `frame()` draws the frame built so far, reads
the window's events and begins the next one; it returns `false` once the
window is closed. Widgets are calls that draw and answer at once (an
immediate-mode interface): `button` returns whether it was clicked this
frame, `slider_int` the value after the user moved it. The program keeps
its state in ordinary variables.

    var app = open_window("Strains", 900, 600)
    var k = 21
    while app.frame():
        app.heading("k-mer counts")
        with w = app.window("Parameters"):
            k = app.slider_int("k", k, 11, 31)
            if app.button("Run"):
                run(k)

A container (`window`, `row`, `column`, `indent`, `plot`) returns a guard:
bound by `with`, the widgets of its block go inside it, and the guard's
drop at the block's end closes it.

`headless(w, h)` makes an app without a window whose frames run on input
the program queues (`click`, `type_text`): the package's tests drive it.
"""

extern "C":
    fn patui_open(title: str, w: int, h: int) -> int
    fn patui_headless(w: int, h: int) -> int
    fn patui_close(h: int)
    fn patui_last_error() -> str
    fn patui_frame(h: int) -> int
    fn patui_end(h: int)
    fn patui_window_begin(h: int, title: str, x: float, y: float) -> int
    fn patui_group_begin(h: int, dir: int) -> int
    fn patui_label(h: int, s: str)
    fn patui_heading(h: int, s: str)
    fn patui_monospace(h: int, s: str)
    fn patui_separator(h: int)
    fn patui_space(h: int, px: float)
    fn patui_button(h: int, s: str) -> int
    fn patui_checkbox(h: int, s: str, v: int) -> int
    fn patui_slider_int(h: int, s: str, v: int, lo: int, hi: int) -> int
    fn patui_slider_float(h: int, s: str, v: float, lo: float, hi: float) -> float
    fn patui_drag_float(h: int, s: str, v: float, speed: float) -> float
    fn patui_text_edit(h: int, s: str, v: str, multiline: int) -> str
    fn patui_combo(h: int, s: str, options: str, v: int) -> int
    fn patui_progress(h: int, frac: float, s: str)
    fn patui_table(h: int, id: str, header: str, rows: str, max_h: float)
    fn patui_plot_begin(h: int, id: str, height: float)
    fn patui_plot_series(h: int, name: str, xs: ptr[float], ys: ptr[float], n: int, kind: int)
    fn patui_plot_end(h: int)
    fn patui_texture(h: int, name: str, rgba: ptr[uint8], w: int, hh: int) -> int
    fn patui_image(h: int, tex: int, scale: float)
    fn patui_request_repaint(h: int)
    fn patui_test_click(h: int, label: str) -> int
    fn patui_test_type(h: int, label: str, s: str) -> int
    fn patui_frames(h: int) -> int
    fn patui_screenshot(h: int, path: str) -> int

class UiError:
    """A window that cannot open (no display, no GPU).

    detail: what failed.
    """
    detail: str

    @trait(Error)
    def message(self) -> str:
        """The error message.

        returns: what failed.
        """
        return self.detail

class Scope:
    """A container's guard: its drop ends the container (bind it with
    `with`).

    h: the app's handle.
    """
    h: int

    def drop(own self):
        """End the container."""
        unsafe:
            patui_end(self.h)

class Plot:
    """A plot being built: its series, drawn when the guard drops.

    h: the app's handle.
    """
    h: int

    def line(self, name: str, xs: list[float], ys: list[float]):
        """A line through the points (xs[i], ys[i]).

        name: the legend's text.
        xs: the x values.
        ys: the y values (as many as xs; the extra ones are left out).
        """
        __series(self.h, name, xs, ys, 0)

    def points(self, name: str, xs: list[float], ys: list[float]):
        """The points (xs[i], ys[i]), unjoined.

        name: the legend's text.
        xs: the x values.
        ys: the y values.
        """
        __series(self.h, name, xs, ys, 1)

    def drop(own self):
        """Draw the plot."""
        unsafe:
            patui_plot_end(self.h)

def __series(h: int, name: str, xs: list[float], ys: list[float], kind: int):
    """Hand a series to the native side (copied).

    h: the app's handle.
    name: the series' name.
    xs: the x values.
    ys: the y values.
    kind: 0 a line, 1 points.
    """
    var n = min(len(xs), len(ys))
    unsafe:
        var px: ptr[float] = alloc(max(n, 1))
        var py: ptr[float] = alloc(max(n, 1))
        for i in range(n):
            px[i] = xs[i]
            py[i] = ys[i]
        patui_plot_series(h, name, px, py, n, kind)
        px.free()
        py.free()

def __joined(xs: list[str], sep: str) -> str:
    """The strings joined, each separator in one replaced by a space.

    xs: the strings.
    sep: the separator.
    returns: the text.
    """
    var parts: list[str] = []
    for x in xs:
        parts.append(x.replace(sep, " ").replace("\n", " "))
    return sep.join(parts)

class App:
    """A window (or a headless app) and the frame being built.

    h: the native handle.
    """
    h: int

    def frame(self) -> bool:
        """Draw the frame built so far, read the window's events (waiting a
        little when nothing changes), and begin the next frame.

        returns: false once the window is closed.
        """
        unsafe:
            return patui_frame(self.h) == 1

    def window(self, title: str, x: float = 30.0, y: float = 60.0) -> Scope:
        """A window inside the app, moved by its title bar; its widgets are
        the `with` block's.

        title: its title (also its identity: two windows need two titles).
        x: its first left edge, in points.
        y: its first top edge.
        returns: its guard.
        """
        unsafe:
            patui_window_begin(self.h, title, x, y)
        return Scope(self.h)

    def row(self) -> Scope:
        """The `with` block's widgets side by side.

        returns: the row's guard.
        """
        unsafe:
            patui_group_begin(self.h, 0)
        return Scope(self.h)

    def column(self) -> Scope:
        """The `with` block's widgets one under the other.

        returns: the column's guard.
        """
        unsafe:
            patui_group_begin(self.h, 1)
        return Scope(self.h)

    def indent(self) -> Scope:
        """The `with` block's widgets in an indented column.

        returns: the column's guard.
        """
        unsafe:
            patui_group_begin(self.h, 2)
        return Scope(self.h)

    def label(self, text: str):
        """A line of text.

        text: the text.
        """
        unsafe:
            patui_label(self.h, text)

    def heading(self, text: str):
        """A heading.

        text: the text.
        """
        unsafe:
            patui_heading(self.h, text)

    def mono(self, text: str):
        """Text in a monospace font.

        text: the text.
        """
        unsafe:
            patui_monospace(self.h, text)

    def separator(self):
        """A horizontal (in a row, vertical) line."""
        unsafe:
            patui_separator(self.h)

    def space(self, points: float):
        """Empty space.

        points: its size.
        """
        unsafe:
            patui_space(self.h, points)

    def button(self, text: str) -> bool:
        """A button.

        text: its text (a test clicks it by this text).
        returns: whether it was clicked this frame.
        """
        unsafe:
            return patui_button(self.h, text) == 1

    def checkbox(self, text: str, value: bool) -> bool:
        """A checkbox.

        text: its text.
        value: whether it is checked.
        returns: whether it is checked after this frame.
        """
        var v = 0
        if value:
            v = 1
        unsafe:
            return patui_checkbox(self.h, text, v) == 1

    def slider_int(self, text: str, value: int, lo: int, hi: int) -> int:
        """A slider over integers.

        text: its text.
        value: its value.
        lo: the lowest value.
        hi: the highest.
        returns: the value after this frame.
        """
        unsafe:
            return patui_slider_int(self.h, text, value, lo, hi)

    def slider(self, text: str, value: float, lo: float, hi: float) -> float:
        """A slider over floats.

        text: its text.
        value: its value.
        lo: the lowest value.
        hi: the highest.
        returns: the value after this frame.
        """
        unsafe:
            return patui_slider_float(self.h, text, value, lo, hi)

    def drag(self, text: str, value: float, speed: float = 0.1) -> float:
        """A number dragged with the mouse, or typed after a double click.

        text: its label.
        value: its value.
        speed: the change per point dragged.
        returns: the value after this frame.
        """
        unsafe:
            return patui_drag_float(self.h, text, value, speed)

    def text(self, label: str, value: str) -> str:
        """A one-line text field.

        label: its label ("" for none; a test types into it by this text).
        value: its text.
        returns: the text after this frame.
        """
        unsafe:
            return patui_text_edit(self.h, label, value, 0)

    def text_area(self, label: str, value: str) -> str:
        """A text field of several lines.

        label: its label.
        value: its text.
        returns: the text after this frame.
        """
        unsafe:
            return patui_text_edit(self.h, label, value, 1)

    def combo(self, text: str, options: list[str], value: int) -> int:
        """A drop-down list.

        text: its label.
        options: the choices.
        value: the chosen one's index.
        returns: the index after this frame.
        """
        unsafe:
            return patui_combo(self.h, text, __joined(options, "\n"), value)

    def progress(self, fraction: float, text: str = ""):
        """A progress bar.

        fraction: how far, from 0 to 1.
        text: its text ("" for none).
        """
        unsafe:
            patui_progress(self.h, fraction, text)

    def table(self, id: str, header: list[str], rows: list[list[str]], max_height: float = 300.0):
        """A table, striped, scrolling when taller than `max_height`.

        id: its identity (two tables need two).
        header: the columns' titles.
        rows: each row's cells.
        max_height: its height at most, in points.
        """
        var lines: list[str] = []
        for r in rows:
            lines.append(__joined(r, "\t"))
        unsafe:
            patui_table(self.h, id, __joined(header, "\t"), "\n".join(lines), max_height)

    def plot(self, id: str, height: float = 200.0) -> Plot:
        """A plot: its series are the `with` block's `line` and `points`
        calls, drawn at the block's end; it zooms and pans with the mouse.

        id: its identity.
        height: its height, in points.
        returns: its guard.
        """
        unsafe:
            patui_plot_begin(self.h, id, height)
        return Plot(self.h)

    def texture(self, name: str, rgba: list[int], width: int, height: int) -> int:
        """An image kept by the app, to show with `image`.

        name: its name.
        rgba: its pixels row by row, 4 bytes each (red, green, blue, alpha).
        width: its width in pixels.
        height: its height.
        returns: its handle.
        """
        var n = width * height * 4
        unsafe:
            var p: ptr[uint8] = alloc(max(n, 1))
            for i in range(min(n, len(rgba))):
                p[i] = uint8(rgba[i] & 255)
            var t = patui_texture(self.h, name, p, width, height)
            p.free()
            return t

    def image(self, texture: int, scale: float = 1.0):
        """Show an image.

        texture: its handle (`texture`).
        scale: its size, times its pixels'.
        """
        unsafe:
            patui_image(self.h, texture, scale)

    def request_repaint(self):
        """The next frame without waiting for input (an animation, a job's
        progress)."""
        unsafe:
            patui_request_repaint(self.h)

    def click(self, label: str) -> bool:
        """Headless: click the widget labelled so in the last frame, on the
        next frame.

        label: the widget's text.
        returns: whether such a widget was drawn.
        """
        unsafe:
            return patui_test_click(self.h, label) == 1

    def type_text(self, label: str, text: str) -> bool:
        """Headless: click the text field labelled so, then type, on the
        next frame.

        label: the field's label.
        text: what is typed.
        returns: whether such a field was drawn.
        """
        unsafe:
            return patui_test_type(self.h, label, text) == 1

    def screenshot(self, path: str) -> bool:
        """Write the next frame drawn to a PNG file.

        path: the file.
        returns: false for a headless app (nothing is drawn).
        """
        unsafe:
            return patui_screenshot(self.h, path) == 1

    def frames(self) -> int:
        """The number of frames begun.

        returns: the count.
        """
        unsafe:
            return patui_frames(self.h)

    def drop(own self):
        """Close the window."""
        unsafe:
            patui_close(self.h)

def open_window(title: str, width: int, height: int) -> App throws UiError:
    """A window.

    title: its title.
    width: its width in points.
    height: its height.
    returns: the app.
    throws UiError: no window can open (no display, no GPU).
    """
    var h = 0
    unsafe:
        h = patui_open(title, width, height)
    if h == 0:
        unsafe:
            raise UiError(patui_last_error())
    return App(h)

def headless(width: int, height: int) -> App:
    """An app without a window: its frames run on the input `click` and
    `type_text` queue (tests).

    width: the screen's width in points.
    height: its height.
    returns: the app.
    """
    unsafe:
        return App(patui_headless(width, height))
