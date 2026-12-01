#!/usr/bin/env node

const fs = require('fs');

/**
 * Summary of a version's CHANGELOG section for the GitHub release.
 * A prerelease (0.1.11-beta.2) uses the section of its base version ([0.1.11]): the
 * CHANGELOG has one entry per version, not per beta.
 * Reads the Keep a Changelog layout used here: `### ✨ **New Features**` headers and
 * top-level `- **Title**` bullets (details on indented lines below are skipped).
 */
function extractChangelogSection(version) {
  try {
    const changelog = fs.readFileSync('CHANGELOG.md', 'utf8').replace(/\r\n/g, '\n');
    const escape = (v) => v.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const findSection = (v) =>
      changelog.match(new RegExp(`^## \\[${escape(v)}\\][^\\n]*\\n([\\s\\S]*?)(?=^## \\[|(?![\\s\\S]))`, 'm'));
    const base = version.replace(/^v/, '').split('-')[0];
    const match = findSection(version.replace(/^v/, '')) || findSection(base);
    if (!match) {
      return null;
    }

    const features = [];
    const improvements = [];
    const bugFixes = [];
    let current = null;

    for (const line of match[1].split('\n')) {
      if (line.startsWith('### ')) {
        const title = line.toLowerCase();
        current = /feature|✨|🚀/.test(title) ? features
          : /bug|fix|🐛/.test(title) ? bugFixes
          : improvements;
        continue;
      }
      // Top-level bullets only: indented lines are the details of the bullet above
      if (current && line.startsWith('- ')) {
        const text = line.slice(2).replace(/\*\*/g, '').replace(/:\s*$/, '').trim();
        if (text) current.push(text);
      }
    }

    const summary = [];
    const add = (title, items, max, noun) => {
      if (items.length === 0) return;
      summary.push(title);
      items.slice(0, max).forEach(item => summary.push(`- ${item}`));
      if (items.length > max) summary.push(`- ...and ${items.length - max} more ${noun}`);
      summary.push('');
    };
    add('**🚀 New Features:**', features, 6, 'features');
    add('**🐛 Bug Fixes:**', bugFixes, 5, 'fixes');
    add('**🔧 Improvements:**', improvements, 3, 'improvements');

    return summary.join('\n').trim() || null;
  } catch (error) {
    console.error('Error reading changelog:', error.message);
    return null;
  }
}

function generateReleaseDescription(version, isPrerelease = false) {
  const changelogSection = extractChangelogSection(version);
  
  // Create description with proper line breaks
  const descriptionParts = [];
  
  // Pre-release warning
  if (isPrerelease) {
    descriptionParts.push('🧪 **Pre-release version for testing** - This version contains experimental features and may have bugs.');
    descriptionParts.push('');
  }
  
  // What's new section
  descriptionParts.push('## 📋 What\'s New');
  descriptionParts.push('');
  descriptionParts.push(changelogSection || 'Check the [full changelog](https://github.com/LuminaKraft/LuminaKraftLauncher/blob/main/CHANGELOG.md) for complete details.');
  descriptionParts.push('');
  
  // Download instructions
  descriptionParts.push('## 📥 Download Instructions');
  descriptionParts.push('');
  // Only what tauri.conf.json bundles (nsis, dmg, appimage); the .app.tar.gz, .sig and
  // latest.json files are for the auto-updater
  descriptionParts.push('### 🪟 **Windows**');
  descriptionParts.push('- **Installer (*_x64-setup.exe)** - Download and run it');
  descriptionParts.push('');
  descriptionParts.push('### 🐧 **Linux**');
  descriptionParts.push('- **AppImage (*.AppImage)** - Portable: make it executable (`chmod +x`) and run it');
  descriptionParts.push('');
  descriptionParts.push('### 🍎 **macOS**');
  descriptionParts.push('- **Apple Silicon DMG (*_aarch64.dmg)** - For M1/M2/M3/M4 Macs');
  descriptionParts.push('- **Intel Mac DMG (*_x64.dmg)** - For Intel Macs');
  descriptionParts.push('');
  descriptionParts.push('_Other files (`.app.tar.gz`, `.sig`, `latest.json`) are used by the automatic updater; you do not need them._');
  descriptionParts.push('');

  // Links section
  descriptionParts.push('## 🔗 Links');
  descriptionParts.push('- 📖 **Full Changelog**: [CHANGELOG.md](https://github.com/LuminaKraft/LuminaKraftLauncher/blob/main/CHANGELOG.md)');
  descriptionParts.push('- 💬 **Discord**: [Join our community](https://discord.gg/5wwpdpu83K)');
  descriptionParts.push('- 🐛 **Report Bugs**: [GitHub Issues](https://github.com/LuminaKraft/LuminaKraftLauncher/issues)');
  descriptionParts.push('- 📖 **Documentation**: [Project README](https://github.com/LuminaKraft/LuminaKraftLauncher/blob/main/README.md)');
  descriptionParts.push('');
  
  // Pre-release warning at the end
  if (isPrerelease) {
    descriptionParts.push('⚠️ **Warning**: This pre-release version may contain bugs. Use at your own risk and provide feedback if you encounter issues.');
  }
  
  return descriptionParts.join('\n');
}

// If called directly from command line
if (process.argv.length >= 3) {
  const version = process.argv[2];
  const isPrerelease = process.argv.includes('--prerelease');
  
  console.log(generateReleaseDescription(version, isPrerelease));
}

module.exports = { generateReleaseDescription, extractChangelogSection }; 