// Keyboard focus, hover contrast, forced-colors boundaries, and motion.
// This file is one JavaScript object literal. screencheck/session.py joins all the files in
// this folder into one object, so methods call each other with `this`.
({
  // Performance numbers gathered since the page began.
  perf() {
    return { cls: window.__scCls || 0 };
  },

  toggles() {
    return [...document.querySelectorAll('[aria-pressed], [aria-checked]')]
      .filter(
        (e) =>
          this.visible(e) &&
          e.hasAttribute('data-control') &&
          !e.closest('[data-estop], [data-check-skip], [role=radiogroup]') &&
          e.getAttribute('role') !== 'radio',
      )
      .map((e) => e.getAttribute('data-control'))
      .slice(0, 15);
  },

  // [motion]: animations that never stop.
  motion() {
    // When a progress bar has no value, the browser animates it. `getAnimations` does not list that animation.
    const bars = [...document.querySelectorAll('progress:not([value])')]
      .filter((e) => this.visible(e) && getComputedStyle(e).appearance !== 'none')
      .map((e) => ['motion', 'progress bar moves with reduced motion requested: ' + this.name(e)]);
    const endless = document
      .getAnimations()
      .filter((a) => a.playState === 'running' && a.effect && a.effect.getComputedTiming().iterations === Infinity)
      .map((a) => [
        'motion',
        'endless animation with reduced motion requested: ' +
          (a.effect.target ? this.name(a.effect.target) : '?') +
          ' ' +
          (a.animationName || a.id || ''),
      ]);
    return bars.concat(endless);
  },

  // [forced-colors]: controls with no border or outline of their own.
  boundaries() {
    const out = [];
    for (const e of this.showing(this.CONTROL_SELECTOR)) {
      if (e.closest('svg, [aria-hidden="true"]') || e.parentElement.closest(this.CONTROL_SELECTOR)) continue;
      if (this.hasBuiltInLook(e) || (e.tagName === 'A' && getComputedStyle(e).display === 'inline')) continue;
      const c = getComputedStyle(e);
      const b = ['Top', 'Right', 'Bottom', 'Left'].some(
        (s) => parseFloat(c['border' + s + 'Width']) >= 1 && c['border' + s + 'Style'] !== 'none',
      );
      if (!b && !(c.outlineStyle !== 'none' && parseFloat(c.outlineWidth) >= 1))
        out.push(['forced-colors', 'no visible boundary in forced colors: ' + this.label(e)]);
    }
    return out;
  },

  // The look of a control, for the [focus] check.
  styleSig(e) {
    const c = getComputedStyle(e);
    return [
      c.outlineStyle,
      c.outlineWidth,
      c.outlineColor,
      c.boxShadow,
      c.borderTopColor,
      c.borderTopWidth,
      c.backgroundColor,
      c.textDecorationLine,
    ].join('|');
  },

  // Returns the radio buttons made with an `input` element that the tool may
  // choose and that a person can see. A visible label is enough. The list leaves
  // out the buttons that the browser draws itself, because the browser always
  // shows which one is chosen.
  drawnRadioInputs() {
    return [...document.querySelectorAll('input[type=radio][data-control]')].filter(
      (e) =>
        !e.disabled && this.mayPress(e) && this.shown(this.radioFace(e)) && !(this.shown(e) && this.hasBuiltInLook(e)),
    );
  },

  // Returns the ID of one radio button that is not chosen in each group.
  drawnRadios() {
    const ids = new Map();
    for (const e of this.drawnRadioInputs().filter((x) => !x.checked)) {
      const group = this.radioGroup(e)[0];
      if (!ids.has(group)) ids.set(group, e.getAttribute('data-control'));
    }
    return [...ids.values()].slice(0, 15);
  },

  // A page can hide the radio button itself, and draw the choice on its label.
  radioFace(e) {
    return this.shown(e) ? e : (e.labels && e.labels[0]) || e;
  },

  // Several elements can share an ID, and a page can hide some of them.
  radio(id) {
    return this.drawnRadioInputs().find((e) => e.getAttribute('data-control') === id);
  },

  radioPoint(id) {
    const face = this.radioFace(this.radio(id));
    face.scrollIntoView({ block: 'center', inline: 'center' });
    return this.pressPoint(face);
  },

  // Returns true if the radio button is chosen. Takes the focus away, because an
  // outline around the focus does not show the choice.
  leaveRadio(id) {
    document.activeElement.blur();
    return this.radio(id).checked;
  },

  // Returns the part of the window that some elements take up, with room for an
  // outline.
  partAround(elements) {
    const ROOM = 3;
    const boxes = elements.map((x) => x.getBoundingClientRect());
    const x = Math.max(Math.floor(Math.min(...boxes.map((r) => r.left)) - ROOM), 0);
    const y = Math.max(Math.floor(Math.min(...boxes.map((r) => r.top)) - ROOM), 0);
    const right = Math.min(Math.ceil(Math.max(...boxes.map((r) => r.right)) + ROOM), window.innerWidth);
    const bottom = Math.min(Math.ceil(Math.max(...boxes.map((r) => r.bottom)) + ROOM), window.innerHeight);
    return { x, y, width: right - x, height: bottom - y };
  },

  // Shows a radio button alone, in a corner of the window, so that two pictures
  // of it can be compared pixel by pixel. A popover is drawn above the page and
  // is placed from the edge of the window, so nothing else on the page can move
  // it or cover it. Returns the part of the window that the button takes up, or
  // null if the page hides the button. putBack() undoes the change.
  showButton(id) {
    const e = this.radio(id);
    if (!this.shown(e)) return null;
    this.setAside(
      e,
      '* {visibility: hidden !important}' +
        '[data-sc-aside] {visibility: visible !important; position: fixed !important; overflow: visible !important;' +
        'inset: 20px auto auto 20px !important; margin: 0 !important}',
    );
    e.popover = 'manual';
    e.showPopover();
    return this.partAround([e]);
  },

  // Hides a radio button and the labels of all other controls. The label of the
  // radio button stays where it is. If a person can't see that label, returns
  // null. Otherwise, returns the part of the window that the label takes up.
  // putBack() undoes the change.
  showLabel(id) {
    const e = this.radio(id);
    const labels = [...(e.labels || [])].filter((x) => this.shown(x));
    if (!labels.length) return null;
    labels[0].scrollIntoView({ block: 'center', inline: 'center' });
    for (const label of labels) label.setAttribute('data-sc-label', '');
    this.setAside(
      e,
      'label:not([data-sc-label]), label:not([data-sc-label]) *, [data-sc-aside] {visibility: hidden !important}',
    );
    return this.partAround(labels);
  },

  // Marks an element, and adds style rules that can use the mark.
  setAside(e, rules) {
    e.setAttribute('data-sc-aside', '');
    const style = document.createElement('style');
    style.id = 'sc-aside';
    style.textContent = rules;
    document.head.append(style);
  },

  putBack() {
    document.getElementById('sc-aside').remove();
    const e = document.querySelector('[data-sc-aside]');
    e.removeAttribute('data-sc-aside');
    for (const label of e.labels || []) label.removeAttribute('data-sc-label');
    e.popover = null;
  },

  // Radio groups: [selected id, an unselected id] for each, to compare how the chosen one is drawn.
  choicePairs() {
    const out = [];
    for (const group of this.showing('[role=radiogroup]')) {
      const radios = [...group.querySelectorAll('[role=radio][data-control]')].filter((e) => this.visible(e));
      const chosen = radios.find((e) => e.getAttribute('aria-checked') === 'true');
      const other = radios.find((e) => e.getAttribute('aria-checked') !== 'true');
      if (chosen && other) out.push([chosen.getAttribute('data-control'), other.getAttribute('data-control')]);
    }
    return out;
  },

  // True if the chosen radio of a pair is drawn the same as the unchosen one (so the choice shows nowhere).
  choiceLooksSame([chosen, other]) {
    const sig = (id) => {
      const e = this.showing('[data-control="' + id + '"]')[0];
      const c = getComputedStyle(e);
      return [this.styleSig(e), c.color, c.fontWeight, c.borderTopStyle].join('|');
    };
    return sig(chosen) === sig(other);
  },

  focusables() {
    return [...document.querySelectorAll(this.CONTROL_SELECTOR)].filter(
      (e) => this.visible(e) && !e.disabled && e.tabIndex >= 0,
    );
  },

  // True if a link goes to the main content of the view now showing. Each view may have a `main` element, and a
  // link to a hidden one opens another view.
  isSkipLink(e) {
    const href = e.getAttribute('href') || '';
    const target = href.startsWith('#') && document.getElementById(href.slice(1));
    return !!target && target.matches('main, [role=main]') && this.visible(target);
  },

  // The control that the first Tab press reaches. It may be hidden until then.
  firstControl() {
    return [...document.querySelectorAll(this.CONTROL_SELECTOR)].find(
      (e) => e.tabIndex >= 0 && !e.disabled && e.checkVisibility({ visibilityProperty: true }),
    );
  },

  // [skip-link]: when controls come before the main content, the first control is a link that jumps past them.
  skipLinkProblems() {
    const first = this.firstControl();
    if (!first || first.closest('main, [role=main]') || this.isSkipLink(first)) return [];
    return [['skip-link', 'the first control is not a link to the main content: ' + this.label(first)]];
  },

  // Puts focus on the skip link. Returns false if the page has no skip link.
  focusSkipLink() {
    const first = this.firstControl();
    if (!first || !this.isSkipLink(first)) return false;
    first.focus();
    return true;
  },

  // [skip-link]: once it has focus, the skip link is in view with nothing over it.
  focusedSkipLinkProblems() {
    const link = document.activeElement;
    const over = this.coveredBy(link);
    const inView = this.shown(link) && this.visiblePart(link);
    link.blur();
    if (!inView) return [['skip-link', 'the skip link is out of view when it has focus: ' + this.label(link)]];
    return over ? [['skip-link', 'the skip link is under ' + over + ' when it has focus: ' + this.label(link)]] : [];
  },

  // Finds what covers the middle of an element and returns its name. If only
  // part of the element is in view, the check uses the middle of that part.
  // Returns '' if nothing covers that point or if the element is scrolled out
  // of sight.
  coveredBy(e) {
    const part = this.visiblePart(e);
    if (!part) return '';
    const hit = this.hitInMiddle(part);
    if (!hit) return 'nothing';
    return hit === e || e.contains(hit) || hit.contains(e) ? '' : this.name(hit);
  },

  // Returns what a person would press in the middle of a rectangle.
  hitInMiddle(r) {
    return document.elementFromPoint((r.left + r.right) / 2, (r.top + r.bottom) / 2);
  },

  // Measures how much of the window's height is free of bars. Also measures how much of that free height lies between
  // `top` and `bottom`. The function measures along a vertical line that is `x` px from the left side of the window.
  spaceBetweenBars(x, top, bottom) {
    const step = 2;
    let space = 0,
      inside = 0;
    for (let y = 1; y < window.innerHeight; y += step) {
      const hit = document.elementFromPoint(x, y);
      if (hit && this.barOf(hit)) continue;
      space += step;
      if (y > top && y < bottom) inside += step;
    }
    return { space, inside };
  },

  focusUnderBar() {
    const e = document.activeElement;
    return e && e !== document.body ? this.underBar(e, `the focused control ${this.label(e)}`) : '';
  },

  // Scrolls to each of the first `count` controls without moving the focus. A browser does that when a person searches
  // for words on the page. Returns a sentence for each control that a bar then covers.
  scrolledUnderBar(count) {
    const inside = this.focusables().slice(0, count);
    return inside.map((e) => {
      e.scrollIntoView({ behavior: 'instant' });
      return this.underBar(e, this.label(e), ' after the page scrolled to it');
    });
  },

  // If a control fits between the bars and a bar covers part of it, returns a sentence with the height of the part that is
  // in sight. If a control is too tall to fit, the part in sight must fill at least 80% of the space between the bars. We
  // leave the other 20% for the outline around the control. The top of a tall link or button must be in sight, because
  // its name is there.
  underBar(e, name, when = '') {
    const part = !this.barOf(e) && this.visiblePart(e);
    if (!part) return '';
    const whole = this.clippedRect(e);
    const { space, inside } = this.spaceBetweenBars((part.left + part.right) / 2, whole.top, whole.bottom);
    const height = Math.round(whole.bottom - whole.top);
    // The measured height can be a few pixels short, because the function measures in steps of 2 px and a border can start
    // between two pixels.
    const tolerance = 4;
    const atTop = document.elementFromPoint((part.left + part.right) / 2, whole.top + tolerance);
    if (e.matches('a, button') && (!atTop || this.barOf(atTop)))
      return `the top of ${name} is not in sight between the bars${when}`;
    // If a control is only a few pixels tall, or if a bar at the side covers
    // it, the control could pass with no part in sight. `inside > 0` prevents
    // that.
    if (inside > 0 && inside >= Math.min(height - tolerance, 0.8 * space)) return '';
    return `${name} is ${height} px tall, but only ${inside} px are in sight between the bars${when}`;
  },

  // Remember each control's unfocused look.
  focusBaseline() {
    window.__scSeen = new Set();
    window.__scBase = new Map(this.focusables().map((e) => [e, this.styleSig(e)]));
    return window.__scBase.size;
  },

  // Returns all the radio buttons in the group of this radio button. A radio
  // button without a name has no group.
  radioGroup(radio) {
    if (!radio.name) return [radio];
    return [...document.querySelectorAll('input[type=radio]')].filter(
      (e) => e.name === radio.name && e.form === radio.form,
    );
  },

  // Lists the controls that the Tab key missed. Tab stops at only one radio
  // button of a group. The check then presses the arrow keys in that group. This
  // function returns the number of radio buttons from which the check does this.
  //
  // An arrow key picks a radio button, and the page can then hide some controls.
  // For that reason, the check makes this list before it presses an arrow key. If
  // the tool must not press a radio button, the check presses no arrow key in that
  // group and does not report its other radio buttons.
  listMissed() {
    const stops = [...window.__scSeen].filter((e) => e.matches('input[type=radio]'));
    const mayPressAll = (stop) => this.radioGroup(stop).every((e) => this.mayPress(e));
    window.__scRadioStops = stops.filter(mayPressAll);
    // The page can move the focus to another control at any moment, such as to a
    // slider for the speed of a train. An arrow key would change that control. If
    // a key is not for one of these radio buttons, the check drops the key.
    window.__scStrayKeys = (key) => {
      const mayPick = window.__scRadioStops.flatMap((e) => this.radioGroup(e));
      if (mayPick.includes(document.activeElement)) return;
      key.preventDefault();
      key.stopImmediatePropagation();
    };
    const leaveAlone = new Set(stops.filter((e) => !mayPressAll(e)).flatMap((e) => this.radioGroup(e)));
    window.__scMissed = [...window.__scBase.keys()].filter(
      (e) => !window.__scSeen.has(e) && !leaveAlone.has(e) && this.visible(e),
    );
    window.addEventListener('keydown', window.__scStrayKeys, { capture: true });
    return window.__scRadioStops.length;
  },

  // Puts the focus on the radio button at `index` in the list of radio buttons
  // that Tab stopped at. Returns the number of radio buttons in its group.
  focusRadioStop(index) {
    window.__scRadioStops[index].focus();
    return this.radioGroup(window.__scRadioStops[index]).length;
  },

  // After an arrow key: is the focus still in the same group of radio buttons?
  isStillInRadioGroup(index) {
    const e = document.activeElement;
    if (!this.radioGroup(window.__scRadioStops[index]).includes(e)) return false;
    window.__scSeen.add(e);
    return true;
  },

  // Returns the names of the controls that the Tab key and the arrow keys missed.
  focusMissed() {
    window.removeEventListener('keydown', window.__scStrayKeys, { capture: true });
    return window.__scMissed.filter((e) => !window.__scSeen.has(e)).map((e) => this.label(e));
  },

  // Returns true when Tab went past the last control. The focus is then outside
  // the page.
  focusLeftPage() {
    return !document.activeElement || document.activeElement === document.body;
  },

  // After a Tab press: does the focused control look different?
  focusNow() {
    const e = document.activeElement;
    if (!e || e === document.body || !window.__scBase || !window.__scBase.has(e)) return null;
    (window.__scSeen = window.__scSeen || new Set()).add(e);
    const same = window.__scBase.get(e) === this.styleSig(e);
    const r = e.getBoundingClientRect();
    // If a list scrolls while Tab moves down it, the focus can seem to jump up
    // in the window. To prevent that, this function adds up how far the
    // window and each container around the control have scrolled. It adds that
    // distance to the position of the control.
    let scrolledY = window.scrollY,
      scrolledX = window.scrollX;
    for (let a = e.parentElement; a; a = a.parentElement) {
      scrolledY += a.scrollTop;
      scrolledX += a.scrollLeft;
    }
    const by = this.coveredBy(e);
    return {
      same,
      covered: by !== '',
      by,
      label: this.label(e),
      id: e.getAttribute('data-control') || '',
      top: r.top + scrolledY,
      left: r.left + scrolledX,
      right: r.right + scrolledX,
      spatial: !!e.closest('[data-keyboard-spatial]:not([data-keyboard-spatial=""])'),
      region: (() => {
        const g = e.closest(
          'main, nav, header, footer, aside, [role=region], [role=navigation], [role=banner], [role=complementary]',
        );
        return g ? this.name(g) : '';
      })(),
    };
  },

  // Text contrast inside one control (for hover).
  contrastIn(id) {
    const root = [...document.querySelectorAll('[data-control="' + id + '"]')].find((x) => this.visible(x));
    if (!root) return [];
    const out = [];
    for (const e of [root, ...root.querySelectorAll('*')]) {
      if (!this.ownText(e) || !this.visible(e) || e.closest('svg')) continue;
      const found = this.contrastOf(e, false); // the hover pass runs in the light theme only, so AA applies
      if (found && found.ratio < found.need)
        out.push([
          'hover-selected',
          'hovered: ' + found.ratio.toFixed(2) + ':1 (needs ' + found.need + '): ' + this.label(e),
        ]);
    }
    return out;
  },
});
