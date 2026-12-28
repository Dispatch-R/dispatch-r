// Measures for grade.py. The checks in the other files report a problem if a value is on the wrong side of a limit.
// These functions return the values themselves.
//
// This file is one JavaScript object literal. screencheck/session.py joins all
// the files in this folder into one object, so methods call each other with
// `this`.
({
  // Returns the ID of each control that a person can see and tap, and the width and height of the box to tap.
  tapSizes() {
    return this.showing(this.CONTROL_SELECTOR)
      .filter((e) => !e.closest('[aria-hidden="true"]') && !this.isInlineLink(e) && this.shown(e))
      .map((e) => {
        const box = this.tapBox(e);
        return { id: e.dataset.control || this.name(e), width: box.width, height: box.height };
      });
  },

  // Returns the size of each piece of text and the number of its characters.
  textSizes() {
    return this.textElements().map((e) => ({
      size: parseFloat(getComputedStyle(e).fontSize),
      characters: this.ownText(e).length,
      text: this.text(e, 40),
    }));
  },

  // Counts the words that are on the screen before a person scrolls.
  wordsBeforeScrolling() {
    const words = (e) => this.ownText(e).split(' ').length;
    return this.textElements()
      .filter((e) => e.getBoundingClientRect().top < window.innerHeight)
      .reduce((sum, e) => sum + words(e), 0);
  },
});
