(function () {
  var root = document.documentElement;
  var key = 'fs-appearance';
  try {
    var mode = localStorage.getItem(key);
    if (mode === 'paper' || mode === 'light') root.dataset.theme = 'light';
    if (mode === 'ink' || mode === 'dark') root.dataset.theme = 'dark';
  } catch (error) { /* 使用服务端主题 */ }

  document.addEventListener('DOMContentLoaded', function () {
    var address = document.getElementById('connection-address');
    address.textContent = location.host;
    address.title = location.host;
    var toggle = document.getElementById('theme-toggle');
    function syncThemeButton() {
      var light = root.dataset.theme === 'light';
      toggle.setAttribute('aria-pressed', String(light));
      toggle.title = light ? '切换到深色' : '切换到浅色';
    }
    syncThemeButton();
    toggle.addEventListener('click', function () {
      root.dataset.theme = root.dataset.theme === 'light' ? 'dark' : 'light';
      try { localStorage.setItem(key, root.dataset.theme); } catch (error) { /* 保留当前页主题 */ }
      syncThemeButton();
    });
  });
})();
