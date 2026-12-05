// "Fit text to the screen" (theme option autoFit). The theme's size is the
// largest the words may get; a slide that would run off the screen at that
// size is made smaller until it fits, so a long verse stays readable and a
// short one keeps the big size. Used by the projector, the live page for
// vMix/OBS and the control window's previews, so all of them break lines alike.
//
// window.bpFitText(box, items, varName, maxPx, opts) → the size it settled on
//   box      the element whose padding box the text must stay inside
//   items    the text elements (verse, reference); hidden ones are ignored
//   varName  the CSS variable on `box` that the items' font-size is built on
//   opts.maxHeight  limit the height further (a lower third), in px
(function () {
  function fitText(box, items, varName, maxPx, opts) {
    opts = opts || {};
    const cs = getComputedStyle(box);
    let availH = box.clientHeight - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom);
    const availW = box.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight);
    if (opts.maxHeight) availH = Math.min(availH, opts.maxHeight);
    if (!(availH > 0) || !(availW > 0) || !(maxPx > 0)) return maxPx;
    // Never smaller than a quarter of the chosen size or 2.2% of the screen:
    // past that a very long passage is better split into two slides.
    const minPx = Math.min(maxPx, Math.max(maxPx * 0.25, box.clientHeight * 0.022));
    const set = (px) => box.style.setProperty(varName, px.toFixed(2) + "px");
    const fits = () => {
      let top = Infinity, bottom = -Infinity;
      for (const el of items) {
        if (!el) continue;
        const r = el.getBoundingClientRect();
        if (!r.height && !r.width) continue;   // display: none
        // A word longer than the line pokes out sideways.
        if (el.scrollWidth > el.clientWidth + 1 || r.width > availW + 1) return false;
        const m = getComputedStyle(el);
        top = Math.min(top, r.top - parseFloat(m.marginTop || 0));
        bottom = Math.max(bottom, r.bottom + parseFloat(m.marginBottom || 0));
      }
      return top === Infinity || bottom - top <= availH + 1;
    };
    set(maxPx);
    if (fits()) return maxPx;
    let lo = minPx, hi = maxPx;
    for (let i = 0; i < 12 && hi - lo > 0.5; i++) {
      const mid = (lo + hi) / 2;
      set(mid);
      if (fits()) lo = mid; else hi = mid;
    }
    set(lo);
    return lo;
  }
  window.bpFitText = fitText;
})();
