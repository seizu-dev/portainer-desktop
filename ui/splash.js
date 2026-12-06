const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const messageEl = document.getElementById('message');
const spinnerEl = document.getElementById('spinner');
const logEl = document.getElementById('log');
const retryEl = document.getElementById('retry');
const settingsEl = document.getElementById('settings');

const MAX_LOG_LINES = 12;
const logLines = [];

function render(status) {
  messageEl.textContent = status.message;
  messageEl.classList.toggle('error', status.error);
  spinnerEl.hidden = status.error;
  retryEl.hidden = !status.error;
  settingsEl.hidden = !status.error;
}

settingsEl.addEventListener('click', () => invoke('open_settings'));

function appendLog(line) {
  logLines.push(line);
  if (logLines.length > MAX_LOG_LINES) logLines.shift();
  logEl.textContent = logLines.join('\n');
  logEl.hidden = false;
}

retryEl.addEventListener('click', () => {
  logLines.length = 0;
  logEl.hidden = true;
  render({ message: '再試行しています…', error: false });
  invoke('retry');
});

listen('status', (e) => render(e.payload));
listen('progress', (e) => appendLog(e.payload));
// リスナー登録前に出たステータスを取りこぼさないよう、現在値も取得する
invoke('get_status').then(render);
