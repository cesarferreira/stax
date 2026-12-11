# stax demo — recorded with k7 (https://github.com/cesarferreira/k7)
# Re-record from repo root with: k7 assets/demo.tape

Output assets/demo.gif

Set Shell "bash"
Set Width 960
Set Height 560
Set FontSize 16
Set Framerate 20
Set Theme "Catppuccin Mocha"
Set Frame "macos"
Set Title "stax — ~/acme-app"
Set Background "#0b2239 #0a7e7a"
Set TypingSpeed 28ms
Set Easing "ease-in-out"
Set Transition 450ms
Set CaptionSize 16
Set WaitPattern "❯$"

Env CLICOLOR_FORCE 1

# Spin up an isolated sandbox repo so the demo is 100% reproducible & offline
Hide
Type "rm -rf /tmp/stax-demo-repo /tmp/stax-demo-origin.git /tmp/stax-demo-home"
Enter
Type "mkdir -p /tmp/stax-demo-repo /tmp/stax-demo-home/.config/stax"
Enter
Type `printf '[branch]\nformat = "{message}"\n[ui]\ntips = false\n' > /tmp/stax-demo-home/.config/stax/config.toml`
Enter
Type "git init --bare -b main /tmp/stax-demo-origin.git >/dev/null 2>&1"
Enter
Type "cd /tmp/stax-demo-repo && git init -b main >/dev/null"
Enter
Type `git config user.name "dev" && git config user.email "dev@acme.dev"`
Enter
Type "git remote add origin /tmp/stax-demo-origin.git"
Enter
Type `echo "# acme-app" > README.md && git add README.md && git commit -m "Initial commit" >/dev/null`
Enter
Type "git push -u origin main >/dev/null 2>&1"
Enter
Type "export HOME=/tmp/stax-demo-home"
Enter
Type "st init --trunk main >/dev/null"
Enter
Type `export PS1='\[\e[1;36m\]~/acme-app\[\e[0m\] \[\e[1;32m\]❯\[\e[0m\] '`
Enter
Type "clear"
Enter
Wait
Sleep 300ms
Show

# ── Beat 1: Stack branches without waiting for PR #1 ─────────────────────────
Caption "1. Stack branches — keep shipping while PR #1 is in review"
Tilt@500ms 3 -5
Sleep 250ms

Type `echo "fn refresh() {}" > api.rs && st create auth-api -am "Token API"`
Enter
Wait
Sleep 500ms

Type `echo "fn login() {}" > ui.rs && st create auth-ui -am "Token UI"`
Enter
Wait
Sleep 500ms

Type `touch tests.rs && st create auth-tests --from auth-api -am "Tests"`
Enter
Wait
Sleep 700ms

# ── Beat 2: Visualize the split stack + zoom in ──────────────────────────────
Tilt@450ms 0 0
Caption "2. Visualize your entire split stack at a glance"
Type "clear && st ls"
Enter
Wait
Sleep 400ms

Zoom@500ms 1.45 20% 24%
Sleep 1.7s
Zoom@450ms 1.0
Sleep 300ms

# ── Beat 3: Amend the base PR & auto-restack descendants ─────────────────────
Caption "3. Amend the base PR — stax rebases every descendant"
Tilt@450ms 3 5
Type `st down && echo "// handle expiry" >> api.rs && st m -a`
Enter
Wait
Sleep 600ms

Type "st ls"
Enter
Wait
Sleep 1.0s

Type "st restack --all"
Enter
Wait
Sleep 950ms

Type "st ls"
Enter
Wait
Sleep 950ms

# ── Beat 4: Single-screen stack health snapshot ──────────────────────────────
Tilt@450ms 0 0
Caption "4. All clear — run st ss to open & link all 3 PRs"
Type "clear && st stats"
Enter
Wait
Sleep 2.1s

# Clean loop reset
Caption ""
Sleep 350ms
