const { invoke } = window.__TAURI__.core;

const form = document.getElementById('form');
const errorEl = document.getElementById('error');
const saveEl = document.getElementById('save');
const distroEl = document.getElementById('distro');
const FIELDS = ['distro', 'image', 'container', 'volume'];

let defaults = null;

function setDistroOptions(names, current) {
  // 一覧にない現在値（アンインストール済みなど）も選択肢として残す
  const all = names.includes(current) || !current ? names : [current, ...names];
  distroEl.replaceChildren(
    ...all.map((name) => {
      const opt = document.createElement('option');
      opt.value = name;
      opt.textContent = names.includes(name) ? name : `${name}（見つかりません）`;
      return opt;
    })
  );
}

function fill(config) {
  if (![...distroEl.options].some((o) => o.value === config.distro)) {
    const names = [...distroEl.options].map((o) => o.value).filter((v) => v !== '');
    setDistroOptions(names, config.distro);
  }
  for (const key of FIELDS) form.elements[key].value = config[key];
}

function showError(message) {
  errorEl.textContent = message;
  errorEl.hidden = !message;
}

async function init() {
  const [view, distros] = await Promise.all([
    invoke('get_config'),
    invoke('list_distros').catch((e) => {
      showError(`ディストリビューション一覧を取得できません: ${e}`);
      return [];
    }),
  ]);
  defaults = view.defaults;
  setDistroOptions(distros, view.current.distro);
  fill(view.current);
}

document.getElementById('defaults').addEventListener('click', () => {
  if (defaults) fill(defaults);
});

document.getElementById('cancel').addEventListener('click', () => invoke('close_settings'));

form.addEventListener('submit', async (e) => {
  e.preventDefault();
  showError('');
  const config = Object.fromEntries(FIELDS.map((k) => [k, form.elements[k].value]));
  saveEl.disabled = true;
  try {
    // 成功するとこのウィンドウは Rust 側で閉じられる
    await invoke('save_config', { config });
  } catch (err) {
    showError(String(err));
    saveEl.disabled = false;
  }
});

init();
