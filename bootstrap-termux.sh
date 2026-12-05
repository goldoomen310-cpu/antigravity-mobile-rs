#!/data/data/com.termux/files/usr/bin/bash
set -euo pipefail

REPO_NAME="${1:-antigravity-mobile-rs}"
GITHUB_USER="${GITHUB_USER:-goldoomen310-cpu}"

git init -b main
git add .
git commit -m "feat: initial 100% Rust Antigravity Mobile Android project"

gh repo create "${GITHUB_USER}/${REPO_NAME}" --private --source=. --remote=origin --push
gh workflow run build-android.yml --repo "${GITHUB_USER}/${REPO_NAME}"
echo "Pushed to https://github.com/${GITHUB_USER}/${REPO_NAME} and triggered Android APK build."
