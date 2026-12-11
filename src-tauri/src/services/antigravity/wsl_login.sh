set -eu
exe="$(command -v agy || printf '%s' "$HOME/.local/bin/agy")"
case "$exe" in
    *.exe|*.cmd) echo "请先在此发行版安装 Linux AGY CLI"; exit 1 ;;
esac
test -x "$exe" || { echo "请先在此发行版安装 Linux AGY CLI"; exit 1; }
root="$(wslpath -a -u "$1")"
test -d "$root"
cd "$root"
mkdir "$root/browser"
cat > "$root/browser/xdg-open" <<'SH'
#!/bin/sh
set -eu
printf '%s\n' "$1" > "$DESKO_AGY_BROWSER_FILE.tmp"
mv -- "$DESKO_AGY_BROWSER_FILE.tmp" "$DESKO_AGY_BROWSER_FILE"
SH
chmod u+x "$root/browser/xdg-open"
unset GEMINI_API_KEY GOOGLE_API_KEY GOOGLE_APPLICATION_CREDENTIALS AGY_ADC_AUTH
unset AGY_CLI_NONINTERACTIVE_HEADLESS
export HOME="$root" GEMINI_HOME="$root/.gemini"
export DESKO_AGY_BROWSER_FILE="$root/browser-url" BROWSER="$root/browser/xdg-open"
export PATH="$root/browser:$PATH"
export AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1 AGY_CLI_DISABLE_AUTO_UPDATE=true
exec timeout --signal=TERM --kill-after=5s 300s "$exe" login
