(() => {
  'use strict';

  const STORAGE_KEY = 'fw-color-scheme';
  const INITIAL_VISIBLE_RELEASES = 6;
  const colorMeta = document.querySelector('meta[name="color-scheme"]');
  const systemDarkMQ = window.matchMedia('(prefers-color-scheme: dark)');

  function getSystemScheme() {
    return systemDarkMQ.matches ? 'dark' : 'light';
  }

  function getRenderedScheme() {
    const content = colorMeta ? colorMeta.content : 'light dark';
    if (content === 'light' || content === 'dark') return content;
    return getSystemScheme();
  }

  function applyStoredScheme(value) {
    if (!colorMeta) return;
    colorMeta.content = value === 'light' || value === 'dark' ? value : 'light dark';
    syncPreviewButtons();
  }

  function readStoredScheme() {
    try {
      const value = localStorage.getItem(STORAGE_KEY);
      return value === 'light' || value === 'dark' ? value : null;
    } catch {
      return null;
    }
  }

  // 两态切换：切到当前渲染主题的反色；若反色恰与系统一致则移除存储以恢复跟随系统
  const themeToggle = document.getElementById('theme-toggle');
  if (themeToggle) {
    themeToggle.addEventListener('click', () => {
      const target = getRenderedScheme() === 'dark' ? 'light' : 'dark';
      try {
        if (target === getSystemScheme()) {
          localStorage.removeItem(STORAGE_KEY);
          applyStoredScheme(null);
        } else {
          localStorage.setItem(STORAGE_KEY, target);
          applyStoredScheme(target);
        }
      } catch {
        applyStoredScheme(target === getSystemScheme() ? null : target);
      }
    });
  }

  window.addEventListener('storage', (event) => {
    if (event.key === STORAGE_KEY) applyStoredScheme(readStoredScheme());
  });

  systemDarkMQ.addEventListener('change', () => {
    if (!readStoredScheme()) syncPreviewButtons();
  });

  // 预览图独立切换（默认 auto 跟随整页主题）
  const previewStage = document.querySelector('.preview-stage');
  const previewBtns = Array.from(document.querySelectorAll('[data-preview-btn]'));

  function syncPreviewButtons() {
    if (!previewStage) return;
    const mode = previewStage.dataset.previewMode;
    const active = mode === 'light' || mode === 'dark' ? mode : getRenderedScheme();
    for (const btn of previewBtns) {
      btn.setAttribute('aria-pressed', String(btn.dataset.previewBtn === active));
    }
  }

  for (const btn of previewBtns) {
    btn.addEventListener('click', () => {
      if (!previewStage) return;
      previewStage.dataset.previewMode = btn.dataset.previewBtn;
      syncPreviewButtons();
    });
  }
  syncPreviewButtons();

  // 复制按钮（Invoker Commands 优先，无原生 CommandEvent 时 click 回退）
  const copyTimers = new WeakMap();
  let lastAnnouncement = '';

  function legacyCopy(text) {
    const prevFocus = document.activeElement;
    const field = document.createElement('textarea');
    field.value = text;
    field.setAttribute('readonly', '');
    field.style.cssText = 'position:fixed;inset-block-start:0;opacity:0';
    document.body.append(field);
    field.select();
    try {
      return document.execCommand('copy');
    } finally {
      field.remove();
      prevFocus?.focus({ preventScroll: true });
    }
  }

  function reportCopy(button, ok) {
    const tip = button.nextElementSibling;
    clearTimeout(copyTimers.get(button));
    button.removeAttribute('data-copied');
    button.removeAttribute('data-failed');
    let msg = ok ? '已复制' : '复制失败';
    if (msg === lastAnnouncement) msg += '\u00A0';
    lastAnnouncement = msg;
    if (tip) tip.textContent = '';
    void button.offsetWidth;
    button.setAttribute(ok ? 'data-copied' : 'data-failed', '');
    setTimeout(() => {
      if (tip) tip.textContent = msg;
    }, 16);
    copyTimers.set(button, setTimeout(() => {
      button.removeAttribute('data-copied');
      button.removeAttribute('data-failed');
      if (tip) tip.textContent = '';
    }, 2000));
  }

  async function handleCopy(button, target) {
    const text = target.textContent ? target.textContent.trim() : '';
    if (!text) return;
    try {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        await navigator.clipboard.writeText(text);
      } else if (!legacyCopy(text)) {
        throw new Error('Copy failed');
      }
      reportCopy(button, true);
    } catch {
      try {
        reportCopy(button, legacyCopy(text));
      } catch {
        reportCopy(button, false);
      }
    }
  }

  if ('CommandEvent' in window) {
    document.addEventListener('command', (event) => {
      if (event.command === '--copy') handleCopy(event.source, event.target);
    }, true);
  } else {
    document.addEventListener('click', (event) => {
      if (event.defaultPrevented) return;
      const button = event.target.closest('button[command="--copy"]');
      if (!button) return;
      const target = document.getElementById(button.getAttribute('commandfor'));
      if (target) handleCopy(button, target);
    });
  }

  // 加载静态 releases.json；失败时保留 HTML 内嵌的 v1.3.1 信息
  function formatBytes(bytes) {
    const mb = (bytes / (1024 * 1024)).toFixed(2);
    return `${bytes.toLocaleString('en-US')} 字节（${mb} MB）`;
  }

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function buildReleaseDetails(rel, isOpen) {
    const details = document.createElement('details');
    details.className = 'release-item';
    if (isOpen) details.open = true;

    const summary = document.createElement('summary');
    const main = el('span', 'rel-summary-main');
    main.append(el('span', 'rel-tag', rel.tag));
    main.append(el('span', 'rel-date', rel.date));
    main.append(el('span', 'license-chip', rel.license === 'proprietary' ? '专有' : 'MIT 历史版本'));
    summary.append(main);
    if (rel.asset && typeof rel.asset.size === 'number') {
      summary.append(el('span', 'rel-size', `${(rel.asset.size / (1024 * 1024)).toFixed(2)} MB`));
    }
    details.append(summary);

    const body = el('div', 'rel-body');
    const sections = Array.isArray(rel.sections) ? rel.sections : [];
    for (const sec of sections) {
      if (!sec.items || !sec.items.length) continue;
      body.append(el('h4', 'rel-sec-title', sec.title || '更新内容'));
      const ul = el('ul', 'rel-bullets');
      for (const item of sec.items) {
        ul.append(el('li', '', item));
      }
      body.append(ul);
    }

    const footer = el('p', 'rel-footer-links');
    if (rel.asset && rel.asset.sha256) {
      const span = document.createElement('span');
      span.append('SHA-256：');
      span.append(el('code', '', rel.asset.sha256));
      footer.append(span);
    }
    if (rel.url) {
      const link = el('a', 'text-link', '查看该版本 Release');
      link.href = rel.url;
      link.target = '_blank';
      link.rel = 'noopener noreferrer';
      footer.append(link);
    }
    body.append(footer);
    details.append(body);
    return details;
  }

  async function loadReleases() {
    const listEl = document.getElementById('release-list');
    const moreBtn = document.getElementById('changelog-more');
    const statusEl = document.getElementById('release-status');
    try {
      const res = await fetch('./releases.json', { cache: 'no-cache' });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = await res.json();
      const releases = Array.isArray(data.releases) ? data.releases : [];
      if (!releases.length) throw new Error('Empty releases');

      const latest = releases[0];
      const mb = (latest.asset.size / (1024 * 1024)).toFixed(2);
      const setText = (id, val) => {
        const node = document.getElementById(id);
        if (node) node.textContent = val;
      };
      setText('hero-version', latest.tag);
      setText('hero-size', `${mb} MB`);
      setText('dl-version', latest.tag);
      setText('dl-license', latest.license === 'proprietary' ? '专有软件' : 'MIT 历史版本');
      setText('dl-filename', latest.asset.name);
      setText('dl-size', formatBytes(latest.asset.size));
      setText('dl-primary-label', `下载 ${latest.tag}`);
      setText('latest-sha256', latest.asset.sha256);

      const dateNode = document.getElementById('dl-date');
      if (dateNode) {
        dateNode.textContent = latest.date;
        dateNode.setAttribute('datetime', latest.date);
      }

      if (listEl) {
        const render = (showAll) => {
          listEl.replaceChildren();
          const slice = showAll ? releases : releases.slice(0, INITIAL_VISIBLE_RELEASES);
          slice.forEach((rel, i) => listEl.append(buildReleaseDetails(rel, i === 0)));
        };
        render(false);
        if (moreBtn && releases.length > INITIAL_VISIBLE_RELEASES) {
          moreBtn.hidden = false;
          moreBtn.textContent = `展开全部 ${releases.length} 个历史版本`;
          moreBtn.addEventListener('click', () => {
            render(true);
            moreBtn.hidden = true;
          }, { once: true });
        }
      }
    } catch {
      if (statusEl) {
        statusEl.hidden = false;
        statusEl.textContent = '未能加载完整历史日志，当前显示内置的 v1.3.2 信息。你仍可点击上方按钮下载或前往 GitHub Releases 查看全部版本。';
      }
    }
  }
  loadReleases();

  // 左侧 Orbit 轨标随滚动同步当前区域
  const navLinks = Array.from(document.querySelectorAll('.orbit-nav a[data-nav]'));
  const observed = navLinks
    .map((a) => ({ link: a, el: document.getElementById(a.dataset.nav) }))
    .filter((entry) => entry.el);

  if ('IntersectionObserver' in window && observed.length) {
    const visibleMap = new Map();
    const observer = new IntersectionObserver((entries) => {
      for (const entry of entries) {
        visibleMap.set(entry.target.id, entry.isIntersecting ? entry.intersectionRatio : 0);
      }
      let currentId = 'top';
      if (window.scrollY > 180) {
        let bestRatio = 0;
        for (const item of observed) {
          if (item.el.id === 'top') continue;
          const ratio = visibleMap.get(item.el.id) || 0;
          if (ratio > bestRatio) {
            bestRatio = ratio;
            currentId = item.el.id;
          }
        }
        if (bestRatio === 0) return;
      }
      for (const item of observed) {
        if (item.el.id === currentId) {
          item.link.setAttribute('aria-current', 'location');
        } else {
          item.link.removeAttribute('aria-current');
        }
      }
    }, { rootMargin: '-18% 0px -60% 0px', threshold: [0, 0.15, 0.4] });

    for (const item of observed) observer.observe(item.el);
  }
})();
