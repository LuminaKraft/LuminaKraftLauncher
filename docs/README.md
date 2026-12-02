# 📚 LuminaKraft Launcher Documentation

This directory contains essential documentation for the LuminaKraft Launcher project.

## 📋 Available Documentation

### Development & Testing
- **[Testing Guide](TESTING_GUIDE.md)** - Comprehensive testing procedures and quality assurance
- **[Lyceris Integration Summary](LYCERIS_INTEGRATION_SUMMARY.md)** - Core Minecraft launcher library integration details
- **[Release Workflow](RELEASE_WORKFLOW.md)** - Complete automated release process and workflow diagram
- **[Privacy](PRIVACY.md)** - What data the launcher sends and where
- **[Troubleshooting (es)](TROUBLESHOOTING.es.md)** - Problemas conocidos y soluciones
- **[Design guide](design/diseno-visual.md)** - Reglas visuales y de i18n que aplica ESLint

## 🚀 Quick Start for Developers

### Development Setup
```bash
# Clone the repository
git clone https://github.com/LuminaKraft/LuminaKraftLauncher.git
cd LuminaKraftLauncher

# Install dependencies
npm install

# Start development server
npm run tauri:dev-stable
```

See `CLAUDE.md` for the local Supabase setup (no production keys needed).

### Creating Releases
All builds are now handled automatically via GitHub Actions:

```bash
# Create a standard release
npm run release patch   # 1.0.0 -> 1.0.1
npm run release minor   # 1.0.0 -> 1.1.0
npm run release major   # 1.0.0 -> 2.0.0

# Create prereleases
npm run release -- 1.0.0-beta.1    # Beta prerelease
npm run release -- 1.0.0-alpha.1   # Alpha prerelease
npm run release -- 1.0.0-rc.1      # Release candidate

# Push to trigger GitHub Actions build
npm run release:push
```

### GitHub Actions Workflow
- **Triggered by**: Git tags (`v*`) or manual dispatch
- **Builds for**: Windows (NSIS + MSI), macOS (Intel + ARM64), Linux (AppImage + packages)
- **Automatic**: Release creation and artifact upload
- **Monitor**: https://github.com/LuminaKraft/LuminaKraftLauncher/actions

## 📖 Project Resources

### Main Documentation
- **[README.md](../README.md)** - Main project documentation
- **[Contributing Guidelines](../CONTRIBUTING.md)** - How to contribute
- **[Code of Conduct](../CODE_OF_CONDUCT.md)** - Community guidelines
- **[Changelog](../CHANGELOG.md)** - Version history

### Technical Resources
- **[Tauri Documentation](https://tauri.app/start/)** - Cross-platform framework (v2)
- **Lyceris** - Minecraft launcher core, used as the `lyceris` crate (see `src-tauri/Cargo.toml`)
- **[React Documentation](https://react.dev/)** - Frontend framework

## 🔧 Development Guidelines

### Code Quality
- Follow existing code style and patterns
- Use TypeScript for type safety
- Test your changes thoroughly
- Update documentation when needed

### Release Process
1. **Development**: Work on features in branches
2. **Testing**: Run comprehensive tests
3. **Version**: Use semantic versioning
4. **Release**: Let GitHub Actions handle builds
5. **Distribution**: Automatic release creation

## 🌍 Multi-Platform Support

The launcher is built for:
- **Windows**: NSIS installer
- **macOS**: DMG (Intel + Apple Silicon)
- **Linux**: AppImage

(Formats as configured in `src-tauri/tauri.conf.json` → `bundle.targets`.)

All builds are generated automatically via GitHub Actions for consistency and reliability.

---

For more detailed information, refer to the individual documentation files or the main project README. 