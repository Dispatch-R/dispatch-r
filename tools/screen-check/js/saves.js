// These methods check what a page shows after it refuses to save a form.
// This file is one JavaScript object literal. screencheck/session.py joins all the files in
// this folder into one object, so methods call each other with `this`.
({
  // The fields that a person fills in.
  FIELDS: 'input, select, textarea, [role=combobox]',

  // Runs before each press on a button that saves a form. Starts to watch for
  // changes in the parts marked `data-announce`, because a screen reader reads
  // those changes aloud. Before the first press, saves the lists in those parts
  // and the fields that are already marked as wrong.
  watchAnnouncements(control) {
    window.__scForm = this.showing('[data-control="' + control + '"]')[0].closest('form');
    window.__scOldLists ??= new Set(this.announcedLists().map((list) => list.textContent));
    window.__scOldWrong ??= new Set(this.markedFields());
    window.__scChanges ??= new MutationObserver((changes) => this.rememberChanged(changes));
    window.__scChanged = new Set();
    for (const part of document.querySelectorAll('[data-announce]'))
      window.__scChanges.observe(part, { childList: true, characterData: true, subtree: true });
  },

  rememberChanged(changes) {
    for (const { target } of changes) {
      const element = target.nodeType === Node.TEXT_NODE ? target.parentElement : target;
      window.__scChanged.add(element && element.closest('[data-announce]'));
    }
  },

  announcedLists() {
    return this.showing('[data-announce] :is(ul, ol, [role=list])');
  },

  // Returns the list of errors. If the page shows no such list, returns
  // undefined. A list of errors has a link to a field that is marked as wrong.
  // A list that is new since the first press is also a list of errors if any
  // field is marked as wrong, or if the list has a link to a field. A list in a
  // part with the role `log`, such as a list of radio calls, never is.
  errorList(wrong) {
    const isNew = (list) => !window.__scOldLists.has(list.textContent);
    const linksToField = (list) =>
      this.targets(list).some((e) => e.matches(this.FIELDS + ', fieldset, [role=radiogroup]'));
    return this.announcedLists().find(
      (list) =>
        !list.closest('[role=log]') &&
        (wrong.some((field) => this.linksTo(list, field)) || (isNew(list) && (wrong.length > 0 || linksToField(list)))),
    );
  },

  // Returns the elements that the links in a list lead to.
  targets(list) {
    return [...list.querySelectorAll('a[href^="#"]')]
      .map((link) => document.getElementById(link.hash.slice(1)))
      .filter(Boolean);
  },

  // Returns true if a link in the list leads to the field, to the group of fields
  // around it, or to another radio button of the same group.
  linksTo(list, field) {
    return this.targets(list).some(
      (e) =>
        e === field ||
        (e.matches('fieldset, [role=radiogroup]') && e.contains(field)) ||
        (field.type === 'radio' && e.type === 'radio' && e.name === field.name),
    );
  },

  markedFields() {
    return this.showing('[aria-invalid=true], :is(input, select, textarea):user-invalid');
  },

  // Returns the fields that the page or the browser marks as wrong after a press.
  // Leaves out a field of another form if it was marked before the first press.
  wrongFields() {
    const form = window.__scForm;
    return this.markedFields().filter((e) => (form && form.contains(e)) || !window.__scOldWrong.has(e));
  },

  // Runs after each press. If the page loaded again, returns null, because the
  // new page does not watch for changes. Otherwise returns a list of the
  // problems. The list is empty if there are none.
  afterSave(press) {
    if (!window.__scChanges) return null;
    const wrong = this.wrongFields();
    const list = this.errorList(wrong);
    if (list) return this.errorListProblems(list, wrong).map((problem) => `after ${press}, ${problem}`);
    return wrong.length
      ? [`after ${press}, ${this.label(wrong[0])} is marked as wrong, but no list of errors shows`]
      : [];
  },

  // The list of errors counts as in view if its top is in view, because a long
  // list may not fit in the window.
  errorListProblems(list, wrong) {
    const { left, top, width, height } = list.getBoundingClientRect();
    const hit = document.elementFromPoint(left + width / 2, top + Math.min(4, height / 2));
    const fields = window.__scForm ? this.showing(this.FIELDS).filter((e) => window.__scForm.contains(e)) : wrong;
    const before = fields.find((e) => e.compareDocumentPosition(list) & Node.DOCUMENT_POSITION_FOLLOWING);
    const noLink = wrong.find((e) => !this.linksTo(list, e));
    const checks = [
      [list.contains(document.activeElement), 'the focus is not on the list of errors'],
      [list.contains(hit), 'the top of the list of errors is not in view'],
      [
        window.__scChanged.has(list.closest('[data-announce]')),
        'the list of errors did not change, so a screen reader stays silent',
      ],
      [!before, 'the list of errors is not above the form'],
      [!noLink, `the list of errors has no link to ${noLink && this.label(noLink)}`],
    ];
    return checks.filter(([good]) => !good).map(([, problem]) => problem);
  },
});
