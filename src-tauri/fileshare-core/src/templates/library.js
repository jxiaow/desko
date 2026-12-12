// 和 home.html 共用列表、上传队列和会话。文件链接始终由服务端提供。
const toolsToggle = document.getElementById('tools-toggle');
const headerTools = document.getElementById('header-tools');
function toggleTools(open) {
  toolsToggle.setAttribute('aria-expanded', String(open));
  headerTools.classList.toggle('shown', open);
}
toolsToggle.addEventListener('click', () => toggleTools(!headerTools.classList.contains('shown')));
document.addEventListener('click', event => {
  if (!event.target.closest('#tools-toggle')) {
    if (headerTools.contains(event.target) && toolsToggle.offsetWidth) toolsToggle.focus();
    toggleTools(false);
  }
  if (!directionFilter.contains(event.target)) directionFilter.open = false;
});
document.addEventListener('keydown', event => {
  if (event.key !== 'Escape') return;
  if (headerTools.classList.contains('shown')) { toggleTools(false); toolsToggle.focus(); }
  if (directionFilter.open) { directionFilter.open = false; directionSummary.focus(); }
});

const syncState = document.getElementById('sync-state');
const healthy = { files: true, history: true };
function syncStatus(view, ok) {
  healthy[view] = ok;
  paintConnection();
}
function paintConnection() {
  const failed = !navigator.onLine || !healthy[filesBlock.hidden ? 'history' : 'files'];
  syncState.parentElement.classList.toggle('degraded', failed);
  syncState.classList.toggle('sr-only', !failed);
  const label = !navigator.onLine ? '网络已断开' : failed ? '同步异常' : '在线';
  if (syncState.textContent !== label) syncState.textContent = label;
}

const boardHead = document.querySelector('.board-head');
function updateInsets() {
  body.style.setProperty('--composer-height', textForm.offsetHeight + 'px');
  body.style.setProperty('--header-height', stageBar.offsetHeight + 'px');
}
const sizes = new ResizeObserver(updateInsets);
sizes.observe(textForm);
sizes.observe(stageBar);
updateInsets();

// 文件名的首尾分别布局，省略中间，保留版本和扩展名。
function enhanceRows(root) {
  root.querySelectorAll('.row-action:not([data-ready])').forEach(action => {
    action.dataset.ready = '1';
    const label = document.createElement('span');
    label.textContent = action.textContent;
    const copy = action.hasAttribute('data-copy');
    if (!action.hasAttribute('aria-label')) action.setAttribute('aria-label', copy ? '复制' : '下载 ' + action.download);
    const glyph = document.getElementById(copy ? 'icon-copy' : 'icon-download');
    action.replaceChildren(glyph.content.cloneNode(true), label);
    if (!copy) {
      const row = action.closest('.msg, .frow');
      const title = row.querySelector('.mname, .fname');
      const name = action.download;
      const chars = Array.from(name);
      const button = document.createElement('button');
      button.className = 'preview-name';
      button.type = 'button';
      button.title = name;
      button.setAttribute('aria-label', '查看 ' + name);
      const first = document.createElement('span');
      first.textContent = chars.length > 12 ? chars.slice(0, -9).join('') : name;
      button.append(first);
      if (chars.length > 12) button.append(chars.slice(-9).join(''));
      button.addEventListener('click', () => showRecord(row));
      title.replaceChildren(button);
    }
  });
  root.querySelectorAll('.mtext').forEach(text => {
    const value = text.textContent;
    if (!/^https?:\/\/[^\s]+$/i.test(value) || text.firstElementChild) return;
    const link = document.createElement('a');
    link.href = value;
    link.target = '_blank';
    link.rel = 'noopener noreferrer';
    link.textContent = value;
    text.replaceChildren(link);
  });
}

const fileDialog = document.getElementById('file-dialog');
const viewer = document.getElementById('viewer');
const removeRecord = document.getElementById('remove-record');
const saveFile = document.getElementById('viewer-download');
let previewRequest;
fileDialog.querySelector('.dlg-close').onclick = () => fileDialog.close();
fileDialog.addEventListener('click', event => {
  if (event.target === fileDialog) fileDialog.close();
});
fileDialog.addEventListener('close', () => {
  previewRequest?.abort();
  viewer.replaceChildren();
  removeRecord.onclick = null;
});
function showRecord(row, more) {
  const download = row.querySelector('a[download]');
  const name = download?.download || row.querySelector('.mname')?.textContent || '文字记录';
  document.getElementById('file-title').textContent = name;
  saveFile.hidden = !download;
  removeRecord.hidden = readOnly || !more;
  if (more && !readOnly) {
    removeRecord.onclick = () => {
      const current = stream.querySelector('.msg[data-id="' + CSS.escape(row.dataset.id) + '"]');
      if (current) deleteMessage(current, current.querySelector('[data-del]'));
      fileDialog.close();
    };
  }
  const detail = row.querySelector('.mmeta')?.textContent || row.querySelector('.fsize').title;
  viewer.textContent = more ? detail + (download ? '。移除记录后，共享目录中的文件仍可下载。' : '') : detail;
  fileDialog.showModal();
  if (!download) return;
  saveFile.href = download.href;
  saveFile.download = name;
  if (more) return;
  const ext = name.split('.').pop().toLowerCase();
  const tag = /^(png|jpe?g|gif|webp|bmp|avif)$/.test(ext) ? 'img'
    : /^(mp4|webm|mov)$/.test(ext) ? 'video' : /^(mp3|wav|m4a|ogg)$/.test(ext) ? 'audio' : '';
  if (tag) {
    const media = document.createElement(tag);
    media.controls = true;
    media.alt = name;
    media.onerror = () => { if (media.isConnected) viewer.textContent = '无法预览，请下载后打开。'; };
    viewer.replaceChildren(media);
    media.src = download.href;
  } else if (/^(txt|log|md|csv|json|xml|css|js|ts|py|rs)$/.test(ext)) {
    const pre = document.createElement('pre');
    pre.textContent = '正在读取…';
    viewer.replaceChildren(pre);
    previewRequest = new AbortController();
    fetch(download.href, { signal: previewRequest.signal, redirect: 'error', headers: { Range: 'bytes=0-65535' } })
      .then(async response => {
        if (!response.ok || Number(response.headers.get('Content-Length')) > 65536) throw Error();
        const size = Number(response.headers.get('Content-Range')?.split('/')[1]);
        pre.textContent = await response.text() + (size > 65536 ? '\n… 仅预览前 64 KB' : '');
      }).catch(() => { pre.textContent = '无法预览，请下载后打开。'; });
  } else viewer.textContent = detail + ' · 请下载后打开';
}

const mode = document.getElementById('select-mode');
const selection = document.getElementById('selection');
const selectAll = document.getElementById('select-all');
const batch = document.getElementById('batch');
const selected = new Set();
let packing = false;
function refreshSelection() {
  document.getElementById('selection-count').textContent = '已选 ' + selected.size;
  batch.disabled = !selected.size || packing;
  selectAll.textContent = selected.size && (selected.size === 100 || selected.size === fileList.querySelectorAll('.frow').length)
    ? '取消全选' : '全选当前列表';
}
function prepareFiles() {
  enhanceRows(fileList);
  const visible = new Set();
  fileList.querySelectorAll('.frow').forEach(row => {
    const link = row.querySelector('a[download]');
    visible.add(link.href);
    if (!row.querySelector('input')) {
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.setAttribute('aria-label', '选择 ' + link.download);
      box.checked = selected.has(link.href);
      box.addEventListener('change', () => {
        if (box.checked && selected.size >= 100) { box.checked = false; toast('每次最多选择 100 个文件'); return; }
        if (box.checked) selected.add(link.href);
        else selected.delete(link.href);
        refreshSelection();
      });
      row.querySelector('.fmain').prepend(box);
    }
  });
  selected.forEach(url => { if (!visible.has(url)) selected.delete(url); });
  refreshSelection();
}
function setSelecting(active) {
  mode.setAttribute('aria-pressed', String(active));
  mode.textContent = active ? '取消' : '多选';
  selection.hidden = !active;
  fileList.classList.toggle('selecting', active);
  if (!active) {
    selected.clear();
    fileList.querySelectorAll('input').forEach(box => { box.checked = false; });
  }
  refreshSelection();
}
mode.addEventListener('click', () => setSelecting(selection.hidden));
selectAll.addEventListener('click', () => {
  const boxes = fileList.querySelectorAll('input');
  const clear = selected.size === boxes.length || selected.size === 100;
  selected.clear();
  boxes.forEach((box, index) => {
    box.checked = !clear && index < 100;
    if (box.checked) selected.add(box.closest('.frow').querySelector('a').href);
  });
  if (!clear && boxes.length > 100) toast('已选前 100 个文件');
  refreshSelection();
});
batch.addEventListener('click', async () => {
  const items = Array.from(selected, url => {
    const query = new URL(url).searchParams;
    return [Number(query.get('share')), query.get('name')];
  });
  packing = true;
  refreshSelection();
  batch.textContent = '打包中…';
  try {
    const response = await fetch('/download-batch', {
      method: 'POST', body: JSON.stringify(items), headers: { 'Content-Type': 'application/json' }, redirect: 'error',
    });
    if (!response.ok) {
      toast(response.headers.get('Content-Type')?.startsWith('text/plain') ? await response.text() : '打包失败，请刷新重试');
      return;
    }
    const save = document.createElement('a');
    save.href = URL.createObjectURL(await response.blob());
    save.download = 'Desko.zip';
    save.click();
    setTimeout(() => URL.revokeObjectURL(save.href), 60000);
    setSelecting(false);
  } catch { toast('下载未完成，请检查连接后重试'); }
  finally {
    packing = false;
    batch.textContent = '打包下载';
    refreshSelection();
  }
});
prepareFiles();
prepareMessages(new Set());
paintConnection();
