/* Built-in Compress — landing page interactions.
   Vanilla JS, no dependencies, no network calls. */
(() => {
  'use strict';

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const clamp = (n, min, max) => Math.max(min, Math.min(max, n));

  /* ---------------- Theme ---------------- */
  const root = document.documentElement;
  root.classList.add('has-js');
  const themeBtn = $('.theme-toggle');
  try {
    const saved = localStorage.getItem('bic-theme');
    if (saved === 'light' || saved === 'dark') root.dataset.theme = saved;
  } catch (_) { /* storage may be unavailable */ }

  function syncThemeLabel() {
    const light = root.dataset.theme === 'light';
    themeBtn.setAttribute('aria-label', light ? 'Switch to dark theme' : 'Switch to light theme');
    themeBtn.title = light ? 'Dark theme' : 'Light theme';
  }
  syncThemeLabel();
  themeBtn.addEventListener('click', () => {
    root.dataset.theme = root.dataset.theme === 'light' ? 'dark' : 'light';
    try { localStorage.setItem('bic-theme', root.dataset.theme); } catch (_) {}
    syncThemeLabel();
  });

  /* ---------------- Header + mobile nav ---------------- */
  const header = $('#header');
  const onScroll = () => header.classList.toggle('scrolled', window.scrollY > 8);
  window.addEventListener('scroll', onScroll, { passive: true });
  onScroll();

  const navToggle = $('.nav-toggle');
  const navLinks = $('#nav-links');
  function setNav(open) {
    navLinks.classList.toggle('open', open);
    navToggle.setAttribute('aria-expanded', String(open));
    navToggle.setAttribute('aria-label', open ? 'Close menu' : 'Open menu');
  }
  navToggle.addEventListener('click', () => setNav(!navLinks.classList.contains('open')));
  $$('a', navLinks).forEach(a => a.addEventListener('click', () => setNav(false)));
  document.addEventListener('keydown', e => { if (e.key === 'Escape') setNav(false); });

  /* ---------------- Scroll reveal ---------------- */
  const revealables = $$('.reveal');
  if (reduced || !('IntersectionObserver' in window)) {
    revealables.forEach(el => el.classList.add('in'));
  } else {
    const revealObserver = new IntersectionObserver(entries => {
      entries.forEach(entry => {
        if (entry.isIntersecting) {
          entry.target.classList.add('in');
          revealObserver.unobserve(entry.target);
        }
      });
    }, { rootMargin: '0px 0px -4% 0px', threshold: 0 });
    revealables.forEach(el => revealObserver.observe(el));
    // Failsafe: never leave content hidden if the observer never reports.
    setTimeout(() => revealables.forEach(el => el.classList.add('in')), 2200);
  }

  /* ---------------- Hero compression animation ---------------- */
  const heroFill = $('#hero-fill');
  const heroSize = $('#hero-size');
  const heroSaved = $('#hero-saved');
  const heroStatus = $('#hero-status');
  const fmtSize = b => b >= 1048576
    ? (b / 1048576).toFixed(1) + ' MB'
    : Math.round(b / 1024) + ' KB';

  function setHeroFrame(p) {
    const eased = p < .82 ? 1 - Math.pow(1 - p / .82, 2) : 1;
    heroFill.style.width = (p * 100).toFixed(1) + '%';
    heroSize.textContent = fmtSize(2621440 + (500000 - 2621440) * eased);
    heroSaved.textContent = '−' + Math.round(80.9 * eased) + '%';
    heroStatus.textContent = p < .9 ? 'working…' : 'done';
  }

  if (reduced) {
    setHeroFrame(1);
  } else {
    let heroStart = null;
    const HERO_MS = 3200;
    function heroLoop(ts) {
      if (heroStart === null) heroStart = ts;
      const raw = ((ts - heroStart) % (HERO_MS + 900)) / HERO_MS;
      setHeroFrame(clamp(raw, 0, 1));
      requestAnimationFrame(heroLoop);
    }
    requestAnimationFrame(heroLoop);
  }

  /* ---------------- Performance counters + bars ---------------- */
  const perfSection = $('.perf-section');
  function runPerf() {
    $$('[data-count]').forEach(el => {
      const target = parseFloat(el.dataset.count);
      const decimals = parseInt(el.dataset.decimals || '0', 10);
      if (reduced) { el.textContent = target.toFixed(decimals); return; }
      const t0 = performance.now();
      const tick = now => {
        const p = clamp((now - t0) / 1100, 0, 1);
        el.textContent = (target * (1 - Math.pow(1 - p, 3))).toFixed(decimals);
        if (p < 1) requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
    });
    $$('[data-width]').forEach(el => { el.style.width = el.dataset.width; });
  }
  if ('IntersectionObserver' in window) {
    const po = new IntersectionObserver(entries => {
      if (entries.some(e => e.isIntersecting)) { runPerf(); po.disconnect(); }
    }, { threshold: .25 });
    po.observe(perfSection);
  } else {
    runPerf();
  }

  /* ---------------- Tabs ---------------- */
  const tabs = $$('[role="tab"]');
  function activateTab(tab) {
    tabs.forEach(t => {
      const active = t === tab;
      t.classList.toggle('is-active', active);
      t.setAttribute('aria-selected', String(active));
      t.tabIndex = active ? 0 : -1;
      const panel = document.getElementById(t.getAttribute('aria-controls'));
      panel.classList.toggle('is-active', active);
      panel.hidden = !active;
    });
  }
  tabs.forEach((tab, i) => {
    tab.addEventListener('click', () => activateTab(tab));
    tab.addEventListener('keydown', e => {
      let next = null;
      if (e.key === 'ArrowRight') next = tabs[(i + 1) % tabs.length];
      else if (e.key === 'ArrowLeft') next = tabs[(i - 1 + tabs.length) % tabs.length];
      else if (e.key === 'Home') next = tabs[0];
      else if (e.key === 'End') next = tabs[tabs.length - 1];
      if (next) { e.preventDefault(); activateTab(next); next.focus(); }
    });
  });

  /* ---------------- Copy buttons ---------------- */
  $$('.copy-btn').forEach(btn => {
    btn.addEventListener('click', async () => {
      const text = $('pre code', btn.closest('.code-block')).textContent;
      let copied = false;
      try {
        await navigator.clipboard.writeText(text);
        copied = true;
      } catch (_) {
        const ta = document.createElement('textarea');
        ta.value = text;
        ta.style.position = 'fixed';
        ta.style.opacity = '0';
        document.body.appendChild(ta);
        ta.select();
        try { copied = document.execCommand('copy'); } catch (_) {}
        ta.remove();
      }
      if (copied) {
        const original = btn.textContent;
        btn.textContent = 'Copied ✓';
        btn.classList.add('done');
        setTimeout(() => { btn.textContent = original; btn.classList.remove('done'); }, 1600);
      }
    });
  });

  /* ---------------- Live compression demo ---------------- */
  const dropzone = $('#dropzone');
  const fileInput = $('#file-input');
  const dropInner = $('.drop-inner');
  const dropPreview = $('#drop-preview');
  const previewImg = $('#preview-img');
  const previewName = $('#preview-name');
  const previewSize = $('#preview-size');
  const statusEl = $('#demo-status');
  const statusText = $('#status-text');
  const resultPanel = $('#result-panel');
  const downloadBtn = $('#download-btn');
  const customBox = $('#custom-target');
  const customValue = $('#custom-value');
  const customUnit = $('#custom-unit');
  const formatSelect = $('#out-format');

  let currentFile = null;
  let currentTarget = 512000;
  let objectUrl = null;
  let previewUrl = null;
  let runId = 0;

  function setStatus(message, kind = '') {
    statusText.textContent = message;
    statusEl.className = 'demo-status' + (kind ? ' ' + kind : '');
  }

  function getTarget() {
    if (currentTarget === 'custom') {
      const n = parseFloat(customValue.value);
      return Number.isFinite(n) && n > 0 ? n * parseFloat(customUnit.value) : 512000;
    }
    return currentTarget;
  }

  $$('.seg').forEach(seg => {
    seg.addEventListener('click', () => {
      $$('.seg').forEach(s => s.classList.remove('is-active'));
      seg.classList.add('is-active');
      currentTarget = seg.dataset.target === 'custom' ? 'custom' : parseInt(seg.dataset.target, 10);
      customBox.hidden = currentTarget !== 'custom';
      if (currentFile) scheduleRun();
    });
  });
  [customValue, customUnit, formatSelect].forEach(el => {
    el.addEventListener('change', () => { if (currentFile) scheduleRun(); });
  });
  let debounce;
  customValue.addEventListener('input', () => { clearTimeout(debounce); debounce = setTimeout(() => { if (currentFile) scheduleRun(); }, 350); });

  async function isAnimatedWebP(file) {
    if (file.type !== 'image/webp') return false;
    try {
      const head = new Uint8Array(await file.slice(0, 64 * 1024).arrayBuffer());
      const text = new TextDecoder('latin1').decode(head);
      return text.includes('ANIM') || text.includes('ANMF');
    } catch (_) { return false; }
  }

  async function showFile(file) {
    if (!file || !/^image\/(jpeg|png|webp)$/.test(file.type)) {
      setStatus('Please choose a JPG, PNG or WebP image.', 'warn');
      return;
    }
    if (file.size > 100 * 1024 * 1024) {
      setStatus('That file is over 100 MB — use the desktop app for files that large.', 'warn');
      return;
    }
    if (await isAnimatedWebP(file)) {
      setStatus('Animated WebP: this browser demo will not flatten it. The desktop app warns and asks first.', 'warn');
      return;
    }
    currentFile = file;
    if (previewUrl) URL.revokeObjectURL(previewUrl);
    previewUrl = URL.createObjectURL(file);
    previewImg.src = previewUrl;
    previewName.textContent = file.name;
    previewSize.textContent = fmtSize(file.size);
    dropInner.hidden = true;
    dropPreview.hidden = false;
    run();
  }

  function clearFile(e) {
    if (e) e.stopPropagation();
    currentFile = null;
    previewImg.removeAttribute('src');
    dropPreview.hidden = true;
    dropInner.hidden = false;
    fileInput.value = '';
    resultPanel.hidden = true;
    downloadBtn.setAttribute('aria-disabled', 'true');
    downloadBtn.removeAttribute('href');
    if (objectUrl) { URL.revokeObjectURL(objectUrl); objectUrl = null; }
    setStatus('Waiting for a file.');
  }
  $('#clear-file').addEventListener('click', clearFile);

  dropzone.addEventListener('click', e => { if (e.target.closest('#clear-file')) return; fileInput.click(); });
  dropzone.addEventListener('keydown', e => {
    if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); fileInput.click(); }
  });
  fileInput.addEventListener('change', () => showFile(fileInput.files[0]));

  let dragDepth = 0;
  dropzone.addEventListener('dragenter', e => { e.preventDefault(); dragDepth++; dropzone.classList.add('drag'); });
  dropzone.addEventListener('dragover', e => { e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; });
  dropzone.addEventListener('dragleave', e => { e.preventDefault(); if (--dragDepth <= 0) { dragDepth = 0; dropzone.classList.remove('drag'); } });
  dropzone.addEventListener('drop', e => {
    e.preventDefault();
    dragDepth = 0;
    dropzone.classList.remove('drag');
    const file = [...(e.dataTransfer.files || [])].find(f => /^image\//.test(f.type));
    if (file) showFile(file);
    else setStatus('Please drop an image file.', 'warn');
  });

  function scheduleRun() { clearTimeout(debounce); debounce = setTimeout(run, 250); }

  const work = document.createElement('canvas');
  const wctx = work.getContext('2d');
  const webpProbe = document.createElement('canvas');
  webpProbe.width = webpProbe.height = 1;
  const webpSupported = webpProbe.toDataURL('image/webp').startsWith('data:image/webp');

  async function loadBitmap(file) {
    if ('createImageBitmap' in window) {
      try { return await createImageBitmap(file); } catch (_) {}
    }
    return new Promise((resolve, reject) => {
      const url = URL.createObjectURL(file);
      const img = new Image();
      img.onload = () => { URL.revokeObjectURL(url); resolve(img); };
      img.onerror = () => { URL.revokeObjectURL(url); reject(new Error('decode failed')); };
      img.src = url;
    });
  }

  let encodePasses = 0;
  const encode = (canvas, mime, quality) => new Promise(resolve => {
    encodePasses += 1;
    try { canvas.toBlob(b => resolve(b), mime, quality); }
    catch (_) { resolve(null); }
  });

  async function bestQuality(canvas, mime, target) {
    const full = await encode(canvas, mime, 1);
    if (!full) return null;
    if (full.size <= target) return { blob: full, quality: 1 };

    let lo = 0.05, hi = 1, best = null;
    for (let i = 0; i < 6; i++) {
      const q = (lo + hi) / 2;
      const blob = await encode(canvas, mime, q);
      if (!blob || !blob.size) break;
      if (blob.size <= target) { best = { blob, quality: q }; lo = q; }
      else hi = q;
    }
    return best;
  }

  function draw(source, w, h, white) {
    work.width = w;
    work.height = h;
    wctx.clearRect(0, 0, w, h);
    if (white) { wctx.fillStyle = '#ffffff'; wctx.fillRect(0, 0, w, h); }
    wctx.drawImage(source, 0, 0, w, h);
  }

  async function run() {
    if (!currentFile) return;
    const id = ++runId;
    const target = getTarget();
    const started = performance.now();
    dropzone.classList.add('busy');
    resultPanel.hidden = true;
    setStatus('Decoding image…', 'busy');

    let source;
    try {
      source = await loadBitmap(currentFile);
    } catch (_) {
      dropzone.classList.remove('busy');
      setStatus('Could not decode that image.', 'warn');
      return;
    }
    if (id !== runId) { closeSource(source); return; }

    const mime = formatSelect.value === 'auto'
      ? (currentFile.type === 'image/jpeg' ? 'image/jpeg'
        : webpSupported ? 'image/webp' : 'image/jpeg')
      : formatSelect.value;
    const converted = mime !== currentFile.type;
    encodePasses = 0;
    const white = mime === 'image/jpeg';
    const scaleBase = Math.min(1, 4096 / Math.max(source.width, source.height));
    const scales = [1, 0.85, 0.72, 0.6, 0.48, 0.38];

    setStatus('Searching for the highest quality that fits…', 'busy');

    let winner = null;
    let dimensionReduced = false;
    for (const s of scales) {
      if (id !== runId) { closeSource(source); return; }
      const w = Math.max(1, Math.round(source.width * scaleBase * s));
      const h = Math.max(1, Math.round(source.height * scaleBase * s));
      draw(source, w, h, white);
      const result = await bestQuality(work, mime, target);
      if (result) {
        winner = result;
        dimensionReduced = s !== 1 || scaleBase !== 1;
        // Prefer the largest dimensions that still fit; stop at first success.
        break;
      }
    }
    closeSource(source);
    if (id !== runId) return;
    dropzone.classList.remove('busy');

    if (!winner) {
      setStatus('Target unreachable — showing the closest achievable size.', 'warn');
      // Last resort: the smallest render still on the canvas, at floor quality.
      winner = { blob: await encode(work, mime, 0.05), quality: 0.05 };
      if (!winner.blob) { setStatus('This browser could not encode that format.', 'warn'); return; }
      dimensionReduced = true;
    }

    const elapsed = Math.round(performance.now() - started);
    const before = currentFile.size;
    const after = winner.blob.size;
    const saved = Math.max(0, Math.round((1 - after / before) * 100));

    $('#stat-before').textContent = fmtSize(before);
    $('#stat-after').textContent = fmtSize(after);
    $('#stat-saved').textContent = '−' + saved + '%';
    $('#detail-quality').textContent = 'quality ' + Math.round(winner.quality * 100) + '%';
    $('#detail-format').textContent = mime.split('/')[1].toUpperCase() + (converted ? ' (converted in demo)' : '');
    $('#detail-ms').textContent = elapsed + ' ms · ' + encodePasses + ' encode passes';
    $('#bar-before').style.width = '100%';
    $('#bar-after').style.width = clamp((after / before) * 100, 2, 100).toFixed(1) + '%';

    if (objectUrl) URL.revokeObjectURL(objectUrl);
    objectUrl = URL.createObjectURL(winner.blob);
    downloadBtn.href = objectUrl;
    const ext = mime === 'image/jpeg' ? 'jpg' : 'webp';
    downloadBtn.download = currentFile.name.replace(/\.[^.]+$/, '') + '-compressed.' + ext;
    downloadBtn.removeAttribute('aria-disabled');
    resultPanel.hidden = false;

    if (after <= target && !dimensionReduced) setStatus('Fit the target. Highest fitting quality selected.', 'ok');
    else if (after <= target) setStatus('Fit the target, after reducing dimensions.', 'warn');
    else setStatus('Target unreachable in this demo — this is the closest achievable size.', 'warn');
  }

  function closeSource(source) {
    if (source && typeof source.close === 'function') source.close();
  }
})();
