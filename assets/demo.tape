# stax demo — recorded with k7 (https://github.com/cesarferreira/k7)
# Re-record from repo root with: robin demo:gif (or k7 assets/demo.tape)
# On macOS, install the recording font with: brew install --cask font-hack-nerd-font

Output assets/demo.gif

Set Shell "zsh"
Set Width 1040
Set Height 640
Set FontFamily "Hack Nerd Font Mono"
Set FontSize 16
Set Framerate 20
Set Theme "Catppuccin Mocha"
Set Frame "macos"
Set Title "project-x"
Set Background "sonoma"
Set TypingSpeed 55ms
Set Easing "ease-in-out"
Set Transition 550ms
Set CaptionSize 16
Set WaitPattern "[➜❯]$"

Env CLICOLOR_FORCE 1

# Prepare an isolated sandbox repo with realistic multi-stack branches
Hide
Type `export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH" STARSHIP_CONFIG="$HOME/.config/starship.toml"`
Enter
Type "rm -rf /tmp/project-x /tmp/project-x-origin.git /tmp/stax-demo-home"
Enter
Type "mkdir -p /tmp/project-x /tmp/stax-demo-home/.config/stax"
Enter
Type `printf '[branch]\nformat = "{message}"\n[ui]\ntips = false\n' > /tmp/stax-demo-home/.config/stax/config.toml`
Enter
Type "git init --bare -b main /tmp/project-x-origin.git >/dev/null 2>&1"
Enter
Type "cd /tmp/project-x && git init -b main >/dev/null"
Enter
Type `git config user.name "Cesar Ferreira" && git config user.email "cesar@acme.dev"`
Enter
Type "git remote add origin /tmp/project-x-origin.git"
Enter
Type `echo "# project-x" > README.md && git add README.md && git commit -m "Initial commit" >/dev/null`
Enter
Type "git push -u origin main >/dev/null 2>&1"
Enter
Type "export HOME=/tmp/stax-demo-home"
Enter
Type "st init --trunk main >/dev/null"
Enter
Type `echo "auth" > auth.md && st create feature/auth -am "Add auth" >/dev/null 2>&1`
Enter
Type `echo "ui" > auth_ui.md && st create feature/auth-ui -am "Add auth UI" >/dev/null 2>&1`
Enter
Type `echo "val" > auth_val.md && st create feature/auth-validation -am "Validate tokens" >/dev/null 2>&1`
Enter
Type `st co feature/auth >/dev/null 2>&1 && echo "fix" >> auth.md && st m -a >/dev/null 2>&1`
Enter
Type `st trunk >/dev/null 2>&1`
Enter
Type `echo "pay" > pay.md && st create feature/payments -am "Add payments" >/dev/null 2>&1`
Enter
Type `echo "api" > pay_api.md && st create feature/payments-api -am "Payments API" >/dev/null 2>&1`
Enter
Type `echo "retry" > retry.md && st create bugfix/payments-retries -am "Fix retries" >/dev/null 2>&1`
Enter
Type `st co feature/payments >/dev/null 2>&1 && echo "fix" >> pay.md && st m -a >/dev/null 2>&1`
Enter
Type `st trunk >/dev/null 2>&1`
Enter
Type `echo "profile" > profile.md && st create feature/profile -am "User profile" >/dev/null 2>&1`
Enter
Type `echo "edit" > profile_edit.md && st create feature/profile-edit -am "Edit profile" >/dev/null 2>&1`
Enter
Type `st co feature/auth >/dev/null 2>&1`
Enter
Wait />$/
# Replace the color emoji with Hack Nerd Font's cloud and keep its two-cell spacing.
Type `st() { if [[ "$1" == ls ]]; then (setopt pipefail; command st "$@" | sed $'s/\u2601\uFE0F/\x1b[38;2;245;245;250m\uF0C2 /g'); else command st "$@"; fi; }`
Enter
Wait />$/
Type `eval "$(starship init zsh)"`
Enter
Wait
Type "clear"
Enter
Wait
Sleep 300ms
Show
Set TypingSpeed 100ms

# ── 1. Multi-stack tree at a glance ──────────────────────────────────────────
Caption "See every stack and what needs restacking"
Sleep 400ms
Type "st ls"
Enter
Wait
Sleep 700ms

Zoom@650ms 1.24 34% 34%
Sleep 2.6s
Zoom@550ms 1.0
Sleep 500ms

# ── 2. Restack the whole stack in one command ────────────────────────────────
Caption "Restack descendants cleanly in milliseconds"
Sleep 400ms
Type "st restack --all"
Enter
Wait
Sleep 2.2s

Type "st ls"
Enter
Wait
Sleep 2.4s

# ── 3. Stack health snapshot ─────────────────────────────────────────────────
Caption "One-screen health check — ready to submit"
Sleep 400ms
Type "clear && st stats"
Enter
Wait
Sleep 3.2s

Caption ""
Sleep 500ms
