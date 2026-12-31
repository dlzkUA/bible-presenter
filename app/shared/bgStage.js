// Shared background stage for the projector and the live-output page.
//
// Two stacked slots: a new background is loaded into the hidden slot while the
// current one keeps playing, and only once the new clip has actually painted a
// frame (or the image has decoded) does it fade in. Switching backgrounds used
// to drop the old one at once and start the new file from nothing, so the
// screen sat black or frozen while a large video opened and decoded.
//
// A background that stays the same across slides is never touched, so a loop
// keeps running smoothly; media slides only pause it underneath, so returning
// to the song resumes instantly instead of reloading the file.
(function () {
  function createBgStage(container) {
    container.innerHTML = "";
    const slots = [0, 1].map(() => {
      const slot = document.createElement("div");
      slot.style.cssText = "position:absolute;inset:0;opacity:0;background-position:center;background-repeat:no-repeat;background-size:cover;transition:opacity 400ms ease;will-change:opacity";
      const v = document.createElement("video");
      v.muted = true; v.loop = true; v.playsInline = true; v.preload = "auto";
      v.setAttribute("muted", ""); v.setAttribute("playsinline", "");
      v.disablePictureInPicture = true;
      v.style.cssText = "position:absolute;inset:0;width:100%;height:100%;object-fit:cover;display:none";
      // Some encoders leave the loop flag unreliable; restart by hand.
      v.addEventListener("ended", () => { try { v.currentTime = 0; v.play(); } catch (e) {} });
      slot.appendChild(v);
      container.appendChild(slot);
      return { el: slot, v, key: null, tok: 0 };
    });
    let active = 0;           // slot currently shown (or last shown)
    let shownKey = null;      // what the active slot displays
    let pendingKey = null;    // what is loading in the other slot
    let token = 0;

    const play = (v) => { try { const p = v.play(); if (p && p.catch) p.catch(() => {}); } catch (e) {} };
    function unload(s) {
      s.v.pause();
      if (s.v.getAttribute("src")) { s.v.removeAttribute("src"); s.v.load(); }
      s.v.style.display = "none";
      s.el.style.backgroundImage = "none";
      s.key = null;
    }
    function applyFit(s, fit) {
      const contain = fit === "contain";
      s.v.style.objectFit = contain ? "contain" : "cover";
      s.el.style.backgroundSize = contain ? "contain" : "cover";
      s.el.style.backgroundColor = contain ? "#000" : "transparent";
    }
    function setDur(ms) {
      const d = Math.max(0, Number(ms) || 0);
      slots.forEach(s => { s.el.style.transition = "opacity " + d + "ms ease"; });
      return d;
    }
    function reveal(s, key, dur) {
      const old = slots[active];
      s.el.style.opacity = "1";
      if (old !== s) {
        old.el.style.opacity = "0";
        const oldTok = old.tok;
        // Release the outgoing clip once it has faded out — unless the slot
        // was reused for a newer background in the meantime.
        setTimeout(() => { if (old.tok === oldTok && old.el.style.opacity === "0") unload(old); }, dur + 80);
      }
      active = slots.indexOf(s);
      shownKey = key;
      pendingKey = null;
    }

    // A newer choice supersedes a background still loading in the other slot.
    function cancelPending() {
      if (pendingKey === null) return;
      token++;
      pendingKey = null;
      unload(slots[1 - active]);
    }

    function set(url, type, fit, durMs) {
      const dur = setDur(durMs);
      if (!url) { clear(dur); return; }
      const key = url + "|" + (type || "") + "|" + (fit || "cover");
      const cur = slots[active];
      if (key === shownKey) {                 // same background: keep it running
        cancelPending();
        if (cur.el.style.opacity !== "1") cur.el.style.opacity = "1";
        if (type === "video" && cur.v.paused) play(cur.v);
        return;
      }
      if (key === pendingKey) return;         // already loading
      // Same file, only the fit changed: restyle in place, no reload.
      if (cur.key && cur.key.split("|")[0] === url && cur.key.split("|")[1] === (type || "")) {
        cancelPending();
        applyFit(cur, fit); cur.key = key; shownKey = key; pendingKey = null;
        cur.el.style.opacity = "1";
        if (type === "video" && cur.v.paused) play(cur.v);
        return;
      }
      const tok = ++token;
      const s = slots[1 - active];
      unload(s);
      s.tok = tok; s.key = key; pendingKey = key;
      applyFit(s, fit);
      s.el.style.opacity = "0";
      let done = false;
      const go = () => { if (done || tok !== token) return; done = true; reveal(s, key, dur); };
      if (type === "video") {
        s.v.style.display = "block";
        s.v.src = url;
        // Fade in on the first PAINTED frame, not on "can play": that is the
        // moment the clip is really on screen.
        const onFrame = () => {
          if (typeof s.v.requestVideoFrameCallback === "function") s.v.requestVideoFrameCallback(() => go());
          else go();
        };
        s.v.addEventListener("playing", onFrame, { once: true });
        s.v.addEventListener("error", go, { once: true });
        play(s.v);
        setTimeout(go, 5000);                // never wait forever on a bad file
      } else {
        const img = new Image();
        img.src = url;
        const show = () => { if (tok !== token) return; s.el.style.backgroundImage = 'url("' + url.replace(/"/g, '\\"') + '")'; go(); };
        if (img.decode) img.decode().then(show, show); else { img.onload = show; img.onerror = show; }
      }
    }

    // A media slide covers the screen: pause the background instead of
    // unloading it, so coming back to the song is instant.
    function pause() { slots.forEach(s => { if (!s.v.paused) s.v.pause(); }); }

    function clear(durMs) {
      const dur = durMs === undefined ? 0 : Math.max(0, Number(durMs) || 0);
      token++;
      pendingKey = null; shownKey = null;
      slots.forEach(s => {
        if (dur) s.el.style.transition = "opacity " + dur + "ms ease";
        s.el.style.opacity = "0";
        const t = s.tok;
        if (dur) setTimeout(() => { if (s.tok === t && s.el.style.opacity === "0") unload(s); }, dur + 80);
        else unload(s);
      });
    }

    return { set, pause, clear };
  }
  window.createBgStage = createBgStage;

  // A slide's own picture or clip, made ready before the crossfade starts:
  // the picture decoded off the main thread, the clip's first frame painted.
  // Starting the fade first made the page stall while a large photo decoded
  // (half a second for a phone photo) and showed a black or frozen frame
  // while a clip opened; in vMix, whose browser draws without the GPU, that
  // is the stutter people see. Resolves with the decoded <img> for pictures
  // (the page shows exactly that bitmap), null otherwise. Never waits longer
  // than maxMs: a slow file still shows, just as before.
  window.slideMediaReady = function (kind, url, video, maxMs) {
    return new Promise((resolve) => {
      let done = false;
      const finish = (v) => { if (!done) { done = true; resolve(v); } };
      setTimeout(() => finish(null), maxMs || 2000);
      if (kind === "image") {
        const img = new Image();
        img.decoding = "async";
        img.src = url;
        const ok = () => finish(img), bad = () => finish(null);
        if (img.decode) img.decode().then(ok, bad); else { img.onload = ok; img.onerror = bad; }
      } else if (kind === "video" && video) {
        const onFrame = () => {
          if (typeof video.requestVideoFrameCallback === "function") video.requestVideoFrameCallback(() => finish(null));
          else finish(null);
        };
        video.addEventListener("playing", onFrame, { once: true });
        video.addEventListener("error", () => finish(null), { once: true });
      } else finish(null);
    });
  };

  // The layer that just faded out: its clip keeps decoding (and sounding)
  // unless it is stopped, so turn the sound down with the fade and release
  // the clip and the picture once the layer is fully hidden — unless the
  // layer was shown again in the meantime, or already holds the next slide
  // (reuseLayer): a clip still opening there is not visible yet, and used to
  // be unloaded by the timer of the slide before it.
  window.reuseLayer = function (layer) { layer._use = (layer._use || 0) + 1; };
  window.retireLayer = function (layer, durMs, videoSel, imgSel) {
    const v = layer.querySelector(videoSel);
    const im = layer.querySelector(imgSel);
    const dur = Math.max(0, Number(durMs) || 0);
    const use = layer._use || 0;
    const taken = () => layer.classList.contains("visible") || (layer._use || 0) !== use;
    if (v && v.getAttribute("src") && !v.muted && dur) {
      const v0 = v.volume, t0 = performance.now();
      const step = () => {
        if (taken()) { v.volume = v0; return; }
        const k = Math.min(1, (performance.now() - t0) / dur);
        v.volume = v0 * (1 - k);
        if (k < 1) requestAnimationFrame(step);
      };
      requestAnimationFrame(step);
    }
    setTimeout(() => {
      if (taken()) return;
      if (v && v.getAttribute("src")) { v.pause(); v.removeAttribute("src"); v.load(); v.volume = 1; }
      if (im) im.remove();
    }, dur + 120);
  };
})();
