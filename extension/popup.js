const $ = (id) => document.getElementById(id);

async function load() {
  const c = await chrome.storage.local.get({ port: 17800, autoCapture: true });
  $('port').value = c.port;
  $('auto').checked = c.autoCapture;
  check();
}

async function check() {
  const port = parseInt($('port').value, 10) || 17800;
  try {
    const res = await fetch(`http://127.0.0.1:${port}/ping`, { cache: 'no-store' });
    const data = await res.json();
    $('status').textContent = data.ok ? `已连接 MDM（${port}）` : '服务响应异常';
    $('status').className = 'status ' + (data.ok ? 'on' : 'off');
  } catch {
    $('status').textContent = '未连接：请先启动 MDM';
    $('status').className = 'status off';
  }
}

$('save').addEventListener('click', async () => {
  await chrome.storage.local.set({
    port: parseInt($('port').value, 10) || 17800,
    autoCapture: $('auto').checked,
  });
  check();
});

$('grab').addEventListener('click', () => {
  chrome.runtime.sendMessage({ type: 'grab-current-tab' }, (r) => {
    $('status').textContent = r && r.ok ? '已加入 MDM 队列' : '加入失败：' + (r ? r.error : '无响应');
    $('status').className = 'status ' + (r && r.ok ? 'on' : 'off');
  });
});

$('port').addEventListener('change', check);
load();