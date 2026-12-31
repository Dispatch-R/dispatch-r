// [lone-word]: one word alone on the last line of a heading, a label, a button,
// a tab, or a choice in a list or menu.
// This file is one JavaScript object literal. screencheck/session.py joins all
// the files in this folder into one object, so methods call each other with
// `this`.
({
  // The style sheet of the page's frame, frame.css, balances the lines of these
  // texts.
  SHORT_TEXTS: 'h1, h2, h3, h4, h5, h6, [role=heading], label, legend, button, [role=button]',

  // Returns the widest space between two words that share a line. If every word
  // is on a line of its own, the function returns half the text size, because a
  // space is narrower than that in most fonts.
  widestSpace(lines, textSize) {
    const spaces = lines.flatMap((line) =>
      line.slice(1).map((word, i) => Math.max(word.left - line[i].right, line[i].left - word.right)),
    );
    return spaces.length ? Math.max(...spaces) : textSize / 2;
  },

  // Returns true if the words can be put on lines of at most `room` px with two
  // words or more on each line.
  fitsWithoutLoneWord(widths, space, room) {
    // fits[3] is true if the first three words of the text can be put on lines
    // with two words or more on each.
    const fits = [true];
    for (let end = 1; end <= widths.length; end++) {
      let width = widths[end - 1];
      for (let start = end - 2; start >= 0; start--) {
        width += space + widths[start];
        if (width > room) break;
        if (fits[start]) fits[end] = true;
      }
    }
    return !!fits[widths.length];
  },

  // Some texts, such as two long words, always have a word alone on a line. The
  // check reports a text only if its words could be put on lines with at least
  // two words each. It skips a text with a `br` element, because the page chose
  // where the line ends.
  loneWordProblems() {
    const out = [];
    for (const [block, nodes] of this.textByBlock()) {
      if (!block.closest(`${this.SHORT_TEXTS}, ${this.OPTION_SELECTOR}`)) continue;
      const inside = [...block.querySelectorAll('*')];
      if (inside.some((e) => e.matches('br') || getComputedStyle(e).display !== 'inline')) continue;
      const words = this.wordRects(nodes);
      // The browser can break a long word in two. The check broken-word reports
      // such a word.
      if (words.some((word) => word.rects.length > 1)) continue;
      const lines = this.linesOf(words).map((line) => line.words);
      if (lines.length < 2 || lines[lines.length - 1].length > 1) continue;
      const style = getComputedStyle(block);
      const room = block.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
      const widths = words.map((word) => word.width);
      const space = this.widestSpace(lines, parseFloat(style.fontSize));
      // The browser rounds the width of the box to a whole number of pixels, so
      // the words can have up to 1 px less room.
      if (!this.fitsWithoutLoneWord(widths, space, room - 1)) continue;
      out.push(['lone-word', `the last line of ${this.label(block)} has only one word`]);
    }
    return out;
  },
});
