# Contributing to DeskFolder

Thank you for your interest in contributing to **DeskFolder**!

DeskFolder is an open-source Windows utility built with **Tauri v2**, **Rust**, **React**, **TypeScript**, and **Zustand**.

## Development Setup

See the [Developer Guide](docs/development/DEVELOPMENT.md) for toolchain prerequisites, repository structure, and architecture details.

```powershell
git clone https://github.com/<your-username>/Deskfolder.git
cd Deskfolder
npm ci
npm run tauri:dev
```

## Before Opening a Pull Request

1. Create a branch from `main` (or the default branch).
2. Run the project checks:
   ```powershell
   npx tsc --noEmit
   npm run build
   cd src-tauri
   cargo test --lib
   cargo clippy --lib --no-deps
   ```
3. Follow the existing design tokens and layout conventions in [docs/design/DESIGN_SYSTEM.md](docs/design/DESIGN_SYSTEM.md).
4. Keep changes focused and include unit tests for new Rust logic or bug fixes.
5. Never commit personal configs, generated executables, or unredacted desktop screenshots.

## Reporting Bugs & Requesting Features

Use the issue templates under [GitHub Issues](https://github.com/i-ayushsingh/Deskfolder/issues). Include your Windows build number, DeskFolder version, and clear reproduction steps.
