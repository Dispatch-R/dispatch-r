// These methods help the [focus-not-obscured] check look at the choices of an open list.
// This file is one JavaScript object literal. screencheck/session.py joins all the files in
// this folder into one object. The methods call each other with `this`.
({
  // Makes the page's text twice as large. A person can do the same in the settings of a browser.
  doubleRootText() {
    document.documentElement.style.setProperty('font-size', '200%', 'important');
  },

  // Lists the controls that open a list, a menu, or a dialog without leaving the page.
  popupOpeners() {
    return [...document.querySelectorAll('[data-control][aria-haspopup]:not([aria-haspopup=false])')]
      .filter((e) => this.visible(e) && !e.disabled && this.mayPressEnter(e))
      .map((e) => e.getAttribute('data-control'));
  },

  // Returns false if the Enter key would press something that the tool must not
  // press. In a text field, that key can press the first button of the form that
  // submits it.
  mayPressEnter(e) {
    const submit = e.matches('input') && e.form && [...e.form.elements].find((x) => x.type === 'submit');
    return this.mayPress(e) && (!submit || this.mayPress(submit));
  },

  // Moves the keyboard focus to a control, so that the tool can press Enter.
  // Returns false if the page shows no such control that the tool may press.
  focusControl(id) {
    const e = this.showing('[data-control="' + id + '"]').find((x) => this.mayPressEnter(x));
    if (e) e.focus();
    return !!e && document.activeElement === e;
  },

  // Finds the choice that the Enter key would pick. In an open list, the focus stays on the list or on a text field.
  // The `aria-activedescendant` attribute of that list or field holds the id of the choice.
  activeChoice() {
    const id = document.activeElement && document.activeElement.getAttribute('aria-activedescendant');
    return id ? document.getElementById(id) : null;
  },

  hasActiveChoice() {
    return !!this.activeChoice();
  },

  // If a person cannot see the active choice, returns a sentence about it. If the list closed, the function looks at the
  // control that has the focus. If there is no problem, returns ''.
  hiddenFocus() {
    const choice = this.activeChoice();
    const e = choice || document.activeElement;
    if (!e || e === document.body) return '';
    const name = (choice ? 'the active choice ' : 'the focused control ') + this.label(e);
    if (!this.visiblePart(e)) return name + ' is out of sight';
    const over = this.coveredBy(e);
    if (over) return over + ' covers ' + name;
    const overList = choice && this.coverOfList(choice.closest('[role=dialog]') || choice.closest('[role=listbox]'));
    return overList ? overList + ' covers part of the open list' : '';
  },

  // Finds an element that covers part of an open list. Tests one point in every 8 px, from the top of the list to the
  // bottom.
  coverOfList(list) {
    const part = list && this.visiblePart(list);
    if (!part) return '';
    for (let y = part.top + 4; y < part.bottom - 4; y += 8) {
      const hit = document.elementFromPoint((part.left + part.right) / 2, y);
      if (hit && !list.contains(hit)) return this.name(hit);
    }
    return '';
  },
});
