// What the click pass needs: which controls to click, where, what changed, what opened.
// This file is one JavaScript object literal. screencheck/session.py joins all the files in
// this folder into one object, so methods call each other with `this`.
({
  // Ids of controls worth clicking, in page order.
  clickable() {
    const out = [];
    for (const e of document.querySelectorAll('[data-control]')) {
      if (!this.visible(e) || e.disabled || this.isChosen(e) || !this.mayPress(e)) continue;
      if (
        e.matches(
          'input[type=text], input[type=search], input[type=number], input[type=email], input[type=password], textarea, select',
        )
      )
        continue;
      if (e.tagName === 'A' && !(e.getAttribute('href') || '').startsWith('#')) continue;
      out.push(e.getAttribute('data-control'));
    }
    return [...new Set(out)];
  },

  // Ids of every control showing now.
  visibleControls() {
    return [
      ...new Set(
        [...document.querySelectorAll('[data-control]')]
          .filter((e) => this.visible(e))
          .map((e) => e.getAttribute('data-control')),
      ),
    ];
  },

  // A short text that identifies the state of the screen. The text has the
  // address, the IDs of the showing controls, and the showing headings. A `*`
  // follows the ID of each chosen control. Clicks that lead to the same state
  // give the same text, and that state is checked once.
  signature() {
    const ids = [...document.querySelectorAll('[data-control]')]
      .filter((e) => this.visible(e))
      .map((e) => e.getAttribute('data-control') + (this.isChosen(e) ? '*' : ''));
    const heads = [...document.querySelectorAll('h1, h2, h3, [role=dialog], [role=menu]')]
      .filter((e) => this.visible(e))
      .map((e) => (e.getAttribute('aria-label') || e.textContent).trim().slice(0, 40));
    return location.hash + '|' + ids.sort().join(',') + '|' + heads.join(',');
  },

  // Controls that open something: menus, pickers, things with data-opens, and
  // the first row of each list.
  openers() {
    const out = [];
    for (const e of document.querySelectorAll('[data-control]')) {
      if (!this.visible(e) || e.disabled || !this.mayPress(e)) continue;
      const hp = e.getAttribute('aria-haspopup');
      if ((hp && hp !== 'false') || e.getAttribute('aria-expanded') === 'false' || e.hasAttribute('data-opens'))
        out.push(e.getAttribute('data-control'));
    }
    for (const l of document.querySelectorAll('[data-list]')) {
      const row = (l.tagName === 'TABLE' ? [...l.querySelectorAll('tbody tr')] : [...l.children]).find((x) =>
        this.visible(x),
      );
      const c = row && (row.matches('[data-control]') ? row : row.querySelector('[data-control]'));
      if (c && !c.disabled && this.mayPress(c)) out.push(c.getAttribute('data-control'));
    }
    return [...new Set(out)];
  },

  // [home]: returns where the Home control is. If no Home control is showing, the result is null.
  home() {
    const all = this.showing('[data-home]'),
      e = all.find((x) => this.mayPress(x)) || all[0];
    if (!e) return null;
    const r = e.getBoundingClientRect(),
      vw = document.documentElement.clientWidth,
      vh = window.innerHeight;
    const x = Math.min(Math.max(r.left + r.width / 2, 0), vw - 1),
      y = Math.min(Math.max(r.top + r.height / 2, 0), vh - 1);
    const hit = document.elementFromPoint(x, y);
    return {
      onScreen:
        r.left >= -0.5 &&
        r.top >= -0.5 &&
        r.right <= vw + 0.5 &&
        r.bottom <= vh + 0.5 &&
        !!hit &&
        (hit === e || e.contains(hit)),
      x,
      y,
    };
  },

  // True for a control that is already chosen (pressed, selected, checked, or current): clicking it
  // correctly changes nothing.
  isChosen(e) {
    const on = (a) => e.getAttribute(a) === 'true';
    return on('aria-pressed') || on('aria-selected') || on('aria-checked') || !!e.checked || this.isCurrent(e);
  },

  isPicked(selector) {
    const e = document.querySelector(selector);
    return !!e && this.isChosen(e);
  },

  // Lists the options that the tool may press, for every setting on the page.
  settings() {
    const options = [...document.querySelectorAll('[data-setting]')];
    return options.filter((e) => this.mayPress(e)).map((e) => e.getAttribute('data-setting'));
  },

  // Lists the options that are picked for one setting. The list has the `data-setting` text of each picked option, such
  // as `dr-theme=dark`.
  pickedOptions(key) {
    const options = [...document.querySelectorAll(`[data-setting^="${key}="]`)];
    return options.filter((e) => this.isChosen(e)).map((e) => e.getAttribute('data-setting'));
  },

  isCurrent(e) {
    const current = e.getAttribute('aria-current');
    return !!current && current !== 'false';
  },

  // True while a CSS animation or transition is still running (not an endless one).
  animating() {
    return document
      .getAnimations()
      .some((a) => a.playState === 'running' && a.effect.getComputedTiming().iterations !== Infinity);
  },

  // Returns false for the emergency stop and for anything inside
  // data-check-skip. The tool must never press them. If `estop` is true, the
  // function allows the emergency stop. If a person clicks a label, the browser
  // also clicks the control of the label, so the function looks at that control
  // too.
  mayPress(e, estop = false) {
    const label = e.closest('label');
    const marks = '[data-check-skip]' + (estop ? '' : ', [data-estop]');
    return ![e, label && label.control].some((x) => x && x.closest(marks));
  },

  // Scrolls to a control, and returns the point in the middle of the control.
  // Returns null if a click there would reach something that the tool must not
  // press, such as an emergency stop in front of the control.
  pressPoint(e, estop = false) {
    e.scrollIntoView({ block: 'center', inline: 'center' });
    const r = e.getBoundingClientRect();
    const point = [r.left + r.width / 2, r.top + r.height / 2];
    return this.mayPressAt(point, estop) ? point : null;
  },

  // Returns false if a click at the point would reach something that the tool
  // must not press.
  mayPressAt(point, estop = false) {
    const hit = document.elementFromPoint(...point);
    return !hit || this.mayPress(hit, estop);
  },

  // Returns the point to tap on a control. The selector picks the control. If the selector matches several controls,
  // the function uses the first match that a person can see and press. The function never uses a control marked
  // `data-check-skip`. The function skips the emergency stop unless `estop` is true.
  tapTarget(selector, estop = false) {
    const e = this.toPress(selector, estop);
    return e ? this.pressPoint(e, estop) : null;
  },

  toPress(selector, estop = false) {
    return this.showing(selector).find((x) => !x.disabled && this.mayPress(x, estop));
  },

  // Returns the place of the control that `tapTarget` picks among all the elements
  // that match the selector. Returns -1 if the tool may press none of them.
  tapIndex(selector) {
    return [...document.querySelectorAll(selector)].indexOf(this.toPress(selector));
  },

  // Returns true if the control is no longer at the point where the tool
  // clicked it. A second click there would press something else. Some pages
  // scroll on purpose after a click. For example, a Next button below a list
  // shows the top of the list. The function skips a link to a place on the
  // page. If a click scrolled the page and moved the focus to another part of
  // the page, the function skips that click too. If a form has mistakes, a list
  // of them appears above the fields and gets the focus. On a short page, that
  // list moves the button that saves the form. The function skips that button
  // if the focus moved.
  movedAway(id, [x, y]) {
    const shown = this.showing('[data-control="' + id + '"]').filter((e) => !e.matches('a[href^="#"]'));
    const focus = document.activeElement;
    const focusMoved = focus && focus !== document.body && !shown.some((e) => e.contains(focus));
    const saves = shown.some((e) => e.matches('[data-submits], :has([data-submits])'));
    if (focusMoved && (saves || window.scrollY !== window.__scScroll)) return false;
    const holdsPoint = (r) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
    return shown.length > 0 && !shown.some((e) => holdsPoint(e.getBoundingClientRect()));
  },

  center(id) {
    // Several elements can share an ID. Prefer one that a person can still
    // choose.
    const shown = [...document.querySelectorAll('[data-control="' + id + '"]')].filter(
      (x) => this.visible(x) && this.mayPress(x),
    );
    const notCurrent = shown.find((x) => !this.isChosen(x) && !x.disabled);
    const e = notCurrent || shown[0];
    return e ? this.pressPoint(e) : null;
  },

  // [replayed-animation]: remember when an interaction starts.
  markAnimations() {
    window.__scMark = document.timeline.currentTime;
  },

  // [replayed-animation]: runs after an interaction that did not change the
  // view. The check looks for animations and transitions that started after the
  // interaction. It skips those on the control itself, on the parts inside the
  // control, and on small elements such as a state indicator. If a page
  // rebuilds or restyles the view around the control, more animations start.
  // The check flags one of those animations if the animation is on an element
  // that holds the control. The check also flags those animations if together
  // they cover most of the window.
  replayedAnimationProblems(control) {
    const ctl = this.showing('[data-control="' + control + '"]')[0];
    if (!ctl) return [];
    const mark = window.__scMark || 0;
    const targets = new Set(
      document
        .getAnimations()
        .filter((a) => a.startTime !== null && a.startTime >= mark && a.effect && a.effect.target)
        .map((a) => a.effect.target)
        .filter((t) => t.isConnected && this.visible(t) && !ctl.contains(t)),
    );
    const big = [...targets].filter((t) => {
      const r = t.getBoundingClientRect();
      return r.width > this.INDICATOR_MAX || r.height > this.INDICATOR_MAX;
    });
    const holder = big.find((t) => t.contains(ctl));
    if (holder)
      return [['replayed-animation', 'an animation replays on ' + this.name(holder) + ', which holds ' + control]];
    const view = document.documentElement.clientWidth * window.innerHeight;
    const area = big.reduce((sum, t) => {
      const r = t.getBoundingClientRect();
      return sum + r.width * r.height;
    }, 0);
    return area >= view * this.REPLAY_VIEW_SHARE
      ? [['replayed-animation', 'animations replay across most of the view after ' + control]]
      : [];
  },

  // Ids of text fields that could be typed in.
  textFields() {
    return this.showing('input[data-control], textarea[data-control]')
      .filter(
        (e) => /^(text|search|email|tel|url|number)?$/.test(e.getAttribute('type') || '') || e.tagName === 'TEXTAREA',
      )
      .filter((e) => !e.disabled && !e.readOnly && this.mayPress(e))
      .map((e) => e.getAttribute('data-control'));
  },

  // After a character was typed: is the field still the focused element, with the caret after the text?
  typingState(control) {
    const e = this.showing('[data-control="' + control + '"]')[0];
    return e
      ? {
          focused: document.activeElement === e,
          caretAtEnd: e.selectionStart === e.value.length,
          typed: e.value.length > 0,
        }
      : null;
  },

  // What a person could see change: markup, form values, address.
  snapshot() {
    const c = document.body.cloneNode(true);
    c.querySelectorAll('[data-live], script, style').forEach((x) => x.remove());
    const f = [...document.querySelectorAll('input, select, textarea')]
      .map((i) => (i.type === 'checkbox' || i.type === 'radio' ? i.checked : i.value))
      .join('|');
    return (
      location.href +
      '\n' +
      f +
      '\n' +
      Math.round(window.scrollX) +
      ',' +
      Math.round(window.scrollY) +
      '\n' +
      c.innerHTML
    );
  },

  // Saves the menus, lists, and dialogs that are open when the page has just
  // loaded. A click opens every other one.
  rememberPopups() {
    window.__scPopupsAtStart = new Set(this.showing(this.POPUP));
  },

  // Saves what the page looks like before the tool clicks `control`. After
  // the click, the tool compares the page with this saved copy.
  rememberPage(control) {
    this.rememberTexts();
    window.__scScroll = window.scrollY;
    const target = this.linkTarget(control);
    // An earlier click can leave the focus on the target, and the page then
    // already draws the outline. The tool takes the focus away, so that it can
    // see the outline appear.
    if (target && target === document.activeElement) target.blur();
    window.__scTargetOutline = target && this.outline(target);
  },

  // Returns the element of this page that the link `control` goes to. If
  // `control` is not a link to an element of this page, returns null.
  linkTarget(control) {
    const link = document.querySelector('a[href^="#"][data-control="' + control + '"]');
    return link && document.getElementById(link.getAttribute('href').slice(1));
  },

  // Returns the style of the outline that a person can see around the element.
  // If there is no such outline, returns ''.
  outline(e) {
    const c = getComputedStyle(e);
    const seen = c.outlineStyle !== 'none' && parseFloat(c.outlineWidth) >= 1 && this.rgba(c.outlineColor)[3] > 0;
    return seen ? [c.outlineStyle, c.outlineWidth, c.outlineColor].join(' ') : '';
  },

  // If a popup that opened after the page loaded holds `x` but not `e`, returns
  // true.
  inOpenedPopup(x, e) {
    const popup = x.closest(this.POPUP);
    const atStart = window.__scPopupsAtStart;
    return !!popup && !!atStart && !atStart.has(popup) && !popup.contains(e);
  },

  // `control` is a link to an element of this page, such as a link from a message
  // above a form to a field with a mistake. If the field is already on the screen,
  // a click on the link moves only the keyboard focus. If the element shows that
  // it has the focus and a person can see the whole element, the function returns
  // true.
  focusFollowedLink(control) {
    const target = document.activeElement;
    if (this.linkTarget(control) !== target) return false;
    // After a mouse click, a browser may not match `:focus-visible` on a group
    // that got the focus, but the page can still draw an outline around the group.
    const outline = this.outline(target);
    const showsFocus = target.matches(':focus-visible') || (outline && outline !== window.__scTargetOutline);
    return Boolean(showsFocus) && this.isInFullView(target);
  },

  // Returns true if the whole element is on the screen and nothing covers its
  // middle.
  isInFullView(e) {
    const part = this.visiblePart(e);
    if (!part || !this.visible(e) || this.coveredBy(e)) return false;
    const whole = e.getBoundingClientRect();
    return part.bottom - part.top > whole.height - 1 && part.right - part.left > whole.width - 1;
  },

  scrollToBottom() {
    window.scrollTo(0, document.documentElement.scrollHeight);
    for (const e of document.querySelectorAll('*')) {
      const c = getComputedStyle(e);
      if (/(auto|scroll)/.test(c.overflowY) && e.scrollHeight > e.clientHeight + 1) e.scrollTop = e.scrollHeight;
    }
  },

  scrollToTop() {
    window.scrollTo(0, 0);
    for (const e of document.querySelectorAll('*')) if (e.scrollTop) e.scrollTop = 0;
  },

  popupNear(trigger, phone) {
    const out = [],
      vw = document.documentElement.clientWidth;
    const t = [...document.querySelectorAll('[data-control="' + trigger + '"]')].find((x) => this.visible(x));
    if (!t) return out;
    let p = null;
    const ref = t.getAttribute('aria-controls') || t.getAttribute('data-opens');
    if (ref) p = this.opensTarget(ref).element; // a reference that is not a selector is reported by opens-in-view
    if (!p || !this.visible(p)) p = [...document.querySelectorAll(this.POPUP)].find((x) => this.visible(x));
    if (!p) return out;
    const a = t.getBoundingClientRect(),
      b = p.getBoundingClientRect();
    const gap =
      Math.max(a.left - b.right, b.left - a.right, a.top - b.bottom, b.top - a.bottom, 0) -
      this.estopStripBetween(a, b);
    for (const es of document.querySelectorAll('[data-estop]')) {
      if (!this.visible(es) || es.contains(p) || p.contains(es)) continue;
      const q = es.getBoundingClientRect();
      if (
        Math.min(q.right, b.right) - Math.max(q.left, b.left) > 4 &&
        Math.min(q.bottom, b.bottom) - Math.max(q.top, b.top) > 4
      )
        out.push(['estop', 'open ' + this.name(p) + ' (from ' + trigger + ') and the emergency stop overlap']);
    }
    const sheet = b.width >= vw - 2;
    // a modal dialog filling most of the window is centered on the screen, not placed beside its control
    const modal = p.matches('[aria-modal=true], [role=dialog]') && b.width * b.height >= vw * window.innerHeight * 0.5;
    if (sheet && phone) {
      const bg = this.rgba(getComputedStyle(p).backgroundColor);
      if (bg[3] < 0.99)
        out.push(['popup-near', 'full-width sheet is see-through: ' + this.name(p) + ' opened by ' + trigger]);
    } else if (gap > 24 && !modal) {
      out.push([
        'popup-near',
        this.name(p) + ' opened ' + Math.round(gap) + 'px from its control ' + trigger + ' (limit 24)',
      ]);
    }
    return out;
  },

  // The element a data-opens value names by id or as a CSS selector: {element} or {error}.
  opensTarget(ref) {
    const byId = document.getElementById(ref);
    if (byId) return { element: byId };
    try {
      return { element: document.querySelector(ref) };
    } catch (error) {
      return { error: error.message };
    }
  },

  // [opens-in-view]: the thing a control opens or selects must be on screen.
  opensInView(trigger) {
    const t = [...document.querySelectorAll('[data-control="' + trigger + '"]')].find((x) =>
      x.hasAttribute('data-opens'),
    );
    if (!t) return [];
    const ref = t.getAttribute('data-opens');
    const found = this.opensTarget(ref);
    if (found.error) return [['opens-in-view', trigger + ' has a data-opens that is not an id or a selector: ' + ref]];
    const el = found.element;
    if (!el || !this.visible(el)) return [['opens-in-view', trigger + ' opens ' + ref + ' but it is not showing']];
    const r = el.getBoundingClientRect(),
      vh = window.innerHeight;
    if (r.top < -1 || r.top > vh * 0.9 || r.bottom < 0)
      return [
        [
          'opens-in-view',
          trigger + ' opens ' + ref + ' off screen (top at ' + Math.round(r.top) + 'px, window ' + vh + 'px)',
        ],
      ];
    return [];
  },

  // Finds every card that has exactly one control. Returns pairs, each with the
  // ID of the control and the card.
  cardsWithControl() {
    const out = [];
    for (const c of document.querySelectorAll('[data-card]')) {
      if (!this.visible(c) || !this.mayPress(c) || c.querySelector('[data-estop], [data-check-skip]')) continue;
      const ids = new Set(
        [...c.querySelectorAll('[data-control]')]
          .filter((x) => this.visible(x))
          .map((x) => x.getAttribute('data-control')),
      );
      if (c.hasAttribute('data-control')) ids.add(c.getAttribute('data-control'));
      if (ids.size === 1) out.push([[...ids][0], c]);
    }
    return out;
  },

  cards() {
    return this.cardsWithControl().map(([control]) => control);
  },

  // Scrolls to one of the cards that `cards` lists, and returns a point near a
  // corner of that card. Returns null if the tool must not press what is at that
  // point.
  cardCorner(index) {
    const card = (this.cardsWithControl()[index] || [])[1];
    if (!card) return null;
    card.scrollIntoView({ block: 'center' });
    const r = card.getBoundingClientRect();
    const point = [Math.min(r.left + 8, window.innerWidth - 1), Math.min(r.top + 8, window.innerHeight - 1)];
    return this.mayPressAt(point) ? point : null;
  },

  // After Escape: menus and sheets still showing.
  popupsLeft() {
    return [...document.querySelectorAll(this.POPUP)].filter((x) => this.visible(x)).map((x) => this.name(x));
  },

  // [announce]: finds the controls that announce something to a screen reader.
  announceControls() {
    return [...document.querySelectorAll('[data-announces]')]
      .filter((e) => this.visible(e) && this.mayPress(e))
      .map((e) => e.getAttribute('data-control') || '');
  },

  announceState() {
    const regions = [...document.querySelectorAll('[data-announce]')];
    return {
      regions: regions.length,
      live: regions.every(
        (r) => r.hasAttribute('aria-live') || /^(status|alert|log)$/.test(r.getAttribute('role') || ''),
      ),
      text: regions.map((r) => r.textContent.trim()).join('|'),
    };
  },

  // [double-tap]: ids of controls that submit something (a move, a save, a call).
  submitters() {
    return this.showing('[data-submits]')
      .filter((e) => this.mayPress(e))
      .map((e) => (e.closest('[data-control]') || e).getAttribute('data-control'))
      .filter((id) => id);
  },

  // Returns the announced text and the number of elements on the page. The
  // double-tap check compares these after one click on a submit control and
  // after two clicks.
  outcome() {
    return { announced: this.announceState().text, elements: document.body.getElementsByTagName('*').length };
  },
});
