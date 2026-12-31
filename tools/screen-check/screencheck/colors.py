"""Checks a page in forced colors and as color-blind people see it."""

import base64
import json
from itertools import combinations

from playwright.sync_api import Error as PlaywrightError

from .report import Place
from .session import click, js, js_with

DEFICIENCIES = ["protanopia", "deuteranopia", "tritanopia", "achromatopsia"]
# Lightness runs from 0 to 255. If the average lightness of two states differs
# by less than this, the check reports that the states look alike.
LUMA_MIN_DIFF = 12
# If two pictures of a radio button differ by less than this many pixels, the
# check reports that they look alike. RADIO_SCALE makes the pictures larger,
# because the browser smooths each curved edge, and in a larger picture the
# smoothing counts for less.
RADIO_SCALE = 4
MIN_CHANGE = 8


def shot(target):
    """A screenshot of an element.

    Raises a PlaywrightError if the element keeps moving or cannot be shown.
    """
    return target.screenshot(timeout=3000, animations="disabled")


def forced_page(run, ctx, target, place):
    """A fresh page of the view with forced colors on."""
    page = run.open(ctx, target, place)
    page.emulate_media(forced_colors="active")
    page.wait_for_timeout(100)
    return page


def toggle_looks_same(page, control):
    """True if a toggle control looks the same before and after a click. None if it cannot be tried."""
    selector = f'[data-control="{control}"]'
    # Several controls can share one ID.
    index = js(page, f"tapIndex({json.dumps(selector)})")
    if index < 0:
        return None
    element = page.locator(selector).nth(index)
    before = shot(element)
    point = js(page, f"tapTarget({json.dumps(selector)})")
    if not point or not click(page, *point):
        return None
    page.wait_for_timeout(150)
    return element.is_visible() and shot(element) == before


def radio_picture(page, control, part):
    """Takes a picture of one part of a radio button: the button or its label.

    `part` is showButton or showLabel. Returns None if a person can't see that part.
    """
    page.mouse.move(0, 0)  # A page can draw a control in another way while the pointer is on it.
    box = js(page, f"{part}({json.dumps(control)})")
    if not box:
        return None
    page.wait_for_timeout(150)
    picture = page.screenshot(clip=box, timeout=3000, animations="disabled")
    js(page, "putBack()")
    return base64.b64encode(picture).decode()


def same_ink(page, before, after):
    """True if two pictures show the same amount of drawing on the same background."""
    old, new = js_with(page, "inkOf", before), js_with(page, "inkOf", after)
    change = abs(new["ink"] - old["ink"]) / RADIO_SCALE**2
    return abs(new["ground"] - old["ground"]) < LUMA_MIN_DIFF and change < MIN_CHANGE


def part_looks_same(page, part, before, after):
    """True if a part looks the same in two pictures.

    An empty mark can move the label. A person does not see that as a mark, so
    a change of the label counts only if the amount of ink changes too. The
    button stays in one place in its pictures, so there each change counts.
    """
    if not before or not after:
        return before == after
    changed = js_with(page, "changedPixels", [before, after])
    if changed is not None and changed / RADIO_SCALE**2 < MIN_CHANGE:
        return True
    return (part == "showLabel" or changed is None) and same_ink(page, before, after)


def radio_looks_same(page, control):
    """True if a radio button looks the same before and after a click.

    Returns None if the button can't be tried. If a mark on the label only moves,
    or if it draws as much as it hides, the check misses it.
    An empty mark that covers a part of the button's border leaves a gap in it. A
    person can see that gap, so it counts as a change.
    """
    parts = ("showButton", "showLabel")
    before = [radio_picture(page, control, part) for part in parts]
    point = js(page, f"radioPoint({json.dumps(control)})")
    if not point or not click(page, *point):
        return None
    if not js(page, f"leaveRadio({json.dumps(control)})"):
        return None
    after = [radio_picture(page, control, part) for part in parts]
    return all(part_looks_same(page, *pictures) for pictures in zip(parts, before, after, strict=True))


def try_state(run, page, place, control, looks_same):
    """Reports a control whose two states look the same. Returns False if the page is as it was before."""
    try:
        same = looks_same(page, control)
    except PlaywrightError as error:
        run.report.add(
            place, "tool-error", f"could not try {control} with forced colors: {str(error).splitlines()[0][:100]}"
        )
        return False
    if same:
        run.report.add(place, "forced-colors", f"{control} looks the same in both states")
    return same is not None


def check_radios(run, target, place, radios):
    """[forced-colors]: a person can see which radio button is chosen."""
    with run.browsing(place.size, place.theme, place.look, scale=RADIO_SCALE) as ctx:
        for control in radios:
            page = forced_page(run, ctx, target, place)
            try_state(run, page, place, control, radio_looks_same)
            page.close()


def check_forced_colors(run, ctx, target, place):
    """[forced-colors]: every control has a boundary. A toggle's two states look different."""
    if not run.report.wants("forced-colors"):
        return
    page = forced_page(run, ctx, target, place)
    run.report.add_all(place, js(page, "boundaries()"))
    for control in js(page, "toggles()"):
        if try_state(run, page, place, control, toggle_looks_same):
            page = run.fresh(page, ctx, target, place)
            page.emulate_media(forced_colors="active")
    for pair in js(page, "choicePairs()"):
        if js(page, f"choiceLooksSame({json.dumps(pair)})"):
            run.report.add(
                place, "forced-colors", f"{pair[0]} (chosen) is drawn like {pair[1]} (not chosen) with forced colors on"
            )
    radios = js(page, "drawnRadios()")
    page.close()
    if radios:
        check_radios(run, target, place, radios)


def lightness_of(scratch, page, states):
    """Index -> average lightness of each data-state element, as now drawn."""
    out = {}
    for index, *_ in states:
        png = shot(page.locator(f'[data-sc-i="{index}"]'))
        if png is not None:
            out[index] = js_with(scratch, "meanLuma", base64.b64encode(png).decode())
    return out


def look_alike_pairs(states, lightness):
    """Pairs of states (same tag and words, different name) whose lightness is too close."""
    for (i, name_a, tag_a, text_a), (j, name_b, tag_b, text_b) in combinations(states, 2):
        same_look = name_a != name_b and tag_a == tag_b and text_a == text_b
        if same_look and i in lightness and j in lightness and abs(lightness[i] - lightness[j]) < LUMA_MIN_DIFF:
            yield name_a, name_b


def check_color_blind(run, ctx, target, place):
    """[color-blind]: states that differ by color must differ in lightness under each color-vision simulation."""
    if not run.report.wants("color-blind"):
        return
    page = run.open(ctx, target, place)
    states = js(page, "states()")
    if len(states) > 1:
        cdp = ctx.new_cdp_session(page)
        scratch = ctx.new_page()
        for deficiency in DEFICIENCIES:
            cdp.send("Emulation.setEmulatedVisionDeficiency", {"type": deficiency})
            page.wait_for_timeout(80)
            for name_a, name_b in look_alike_pairs(states, lightness_of(scratch, page, states)):
                run.report.add(place, "color-blind", f"states {name_a} and {name_b} look alike under {deficiency}")
        scratch.close()
    page.close()


def check_forced_and_colorblind(run, target, views, look):
    """Runs both checks on every view at a phone and a desktop size."""
    for size in ("412", "1280"):
        with run.browsing(size, "light", look) as ctx:
            for view in sorted(views):
                place = Place(target.name, size, "light", look, view)
                check_forced_colors(run, ctx, target, place)
                check_color_blind(run, ctx, target, place)
