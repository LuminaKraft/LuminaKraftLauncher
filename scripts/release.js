#!/usr/bin/env node

import { execSync } from 'child_process';
import fs from 'fs';
import readline from 'readline';

// ANSI color codes for terminal output
const colors = {
  reset: '\x1b[0m',
  bright: '\x1b[1m',
  red: '\x1b[31m',
  green: '\x1b[32m',
  yellow: '\x1b[33m',
  cyan: '\x1b[36m'
};

function log(message, color = 'reset') {
  console.log(`${colors[color]}${message}${colors.reset}`);
}

// Helper function to prompt user for input
function promptUser(question) {
  const rl = readline.createInterface({
    input: process.stdin,
    output: process.stdout
  });

  return new Promise((resolve) => {
    rl.question(question, (answer) => {
      rl.close();
      resolve(answer.toLowerCase().trim());
    });
  });
}

// Repository configuration
const REPO_OWNER = 'LuminaKraft';
const REPO_NAME = 'LuminaKraftLauncher';

function validateVersion(version) {
  const semverRegex = /^\d+\.\d+\.\d+(-[a-zA-Z0-9.-]+)?$/;
  if (!semverRegex.test(version)) {
    log(`❌ Invalid version format: ${version}`, 'red');
    log(`   Expected format: X.Y.Z or X.Y.Z-suffix (e.g., 1.0.0 or 1.0.0-beta.1)`, 'yellow');
    process.exit(1);
  }
}

function updateVersion(newVersion, isPrerelease = false) {
  const files = [
    {
      path: 'package.json',
      update: (content) => {
        const pkg = JSON.parse(content);
        pkg.version = newVersion;
        pkg.isPrerelease = isPrerelease;
        return JSON.stringify(pkg, null, 2);
      }
    },
    {
      path: 'src-tauri/tauri.conf.json',
      update: (content) => {
        const config = JSON.parse(content);
        config.version = newVersion;
        return JSON.stringify(config, null, 2);
      }
    },
    {
      path: 'src-tauri/Cargo.toml',
      update: (content) => {
        return content.replace(/version\s*=\s*".*?"/, `version = "${newVersion}"`);
      }
    },
    {
      path: 'src/components/Layout/Sidebar.tsx',
      update: (content) => {
        return content.replace(/const currentVersion = ".*?"/, `const currentVersion = "${newVersion}"`);
      }
    },
    {
      // Otherwise the next cargo build rewrites it and leaves an uncommitted change
      path: 'src-tauri/Cargo.lock',
      update: (content) => {
        return content.replace(
          /(name = "luminakraft-launcher"\r?\nversion = ")[^"]*(")/,
          `$1${newVersion}$2`
        );
      }
    }
  ];

  log(`📝 Updating version to ${newVersion}${isPrerelease ? ' (pre-release)' : ''} in all files...`, 'cyan');
  
  files.forEach(file => {
    try {
      if (fs.existsSync(file.path)) {
        const content = fs.readFileSync(file.path, 'utf8');
        const updatedContent = file.update(content);
        fs.writeFileSync(file.path, updatedContent);
        log(`  ✅ Updated ${file.path}`, 'green');
      } else {
        log(`  ⚠️ File not found: ${file.path}`, 'yellow');
      }
    } catch (error) {
      log(`  ❌ Error updating ${file.path}: ${error.message}`, 'red');
      process.exit(1);
    }
  });
}

async function commitAndTag(version, isPrerelease = false) {
  log('📝 Creating Git commit and tag...', 'cyan');
  const tagName = `v${version}`;
  
  try {
    // Check if tag already exists
    try {
      execSync(`git rev-parse ${tagName}`, { stdio: 'pipe' });
      // If we get here, the tag exists
      log(`⚠️ Tag '${tagName}' already exists`, 'yellow');
      
      const answer = await promptUser(`Do you want to replace the existing tag '${tagName}'? (y/N): `);
      
      if (answer !== 'y' && answer !== 'yes') {
        log('❌ Aborted: Tag replacement cancelled by user', 'red');
        process.exit(1);
      }
      
      log(`🗑️ Deleting existing tag '${tagName}'...`, 'cyan');
      // Delete the tag locally
      execSync(`git tag -d ${tagName}`, { stdio: 'pipe' });
      
      // Try to delete the tag remotely (might fail if it doesn't exist remotely)
      try {
        execSync(`git push origin :refs/tags/${tagName}`, { stdio: 'pipe' });
        log(`  ✅ Deleted remote tag '${tagName}'`, 'green');
      } catch (error) {
        log(`  ℹ️ Remote tag '${tagName}' didn't exist or couldn't be deleted`, 'yellow');
      }
      
    } catch (error) {
      // Tag doesn't exist, which is good
    }

    // Check if there are changes to commit
    const status = execSync('git status --porcelain', { encoding: 'utf8' });
    if (!status.trim()) {
      log('  ℹ️ No changes to commit', 'yellow');
      return;
    }

    // Files that belong in the release commit: the 4 version files (bumped above)
    // plus CHANGELOG.md (edited manually before running this script).
    const versionFiles = [
      'package.json',
      'src-tauri/tauri.conf.json',
      'src-tauri/Cargo.toml',
      'src/components/Layout/Sidebar.tsx',
      'src-tauri/Cargo.lock'
    ];
    const releaseFiles = [...versionFiles, 'CHANGELOG.md'];

    // Warn about unstaged changes in files that are NOT part of the release commit
    const statusLines = status.trim().split('\n');
    const unstagedChanges = statusLines.filter(line => {
      const file = line.slice(3).trim();
      return line.startsWith(' M') && !releaseFiles.includes(file);
    });

    if (unstagedChanges.length > 0) {
      log('  ⚠️ Warning: There are unstaged changes in other files:', 'yellow');
      unstagedChanges.forEach(line => log(`    ${line}`, 'yellow'));
      log('  ℹ️ Only committing version files + CHANGELOG.md. Please commit other changes separately.', 'cyan');
    }

    // Stage version files + CHANGELOG.md
    releaseFiles.forEach(file => {
      try {
        execSync(`git add ${file}`, { stdio: 'pipe' });
      } catch (error) {
        // File might not exist or have changes, ignore
      }
    });
    
    // Check if any release files were actually staged
    const stagedStatus = execSync('git status --porcelain', { encoding: 'utf8' })
      .split('\n')
      .filter(line => line.startsWith('A ') || line.startsWith('M ')); // Only look for added or modified files
    if (!stagedStatus.length) {
      log('  ℹ️ No version files to commit', 'yellow');
      return;
    }

    // Remind the maintainer if CHANGELOG.md was NOT updated for this release
    const changelogStaged = stagedStatus.some(line => line.slice(3).trim() === 'CHANGELOG.md');
    if (!changelogStaged) {
      log('  ⚠️ CHANGELOG.md has no changes — did you forget to add an entry for this version?', 'yellow');
    }

    // Create commit
    const commitMessage = `Release v${version}${isPrerelease ? ' (pre-release)' : ''}`;
    // Commit signed (-S) so GitHub marks it as Verified (requires local GPG key configured)
    execSync(`git commit -S -m "${commitMessage}"`, { stdio: 'inherit' });
    
    // Create tag
    const tagMessage = `Version ${version}${isPrerelease ? ' (pre-release)' : ''}`;
    // Create a signed tag (-s) so it appears as Verified on GitHub
    execSync(`git tag -s ${tagName} -m "${tagMessage}"`, { stdio: 'inherit' });
    
    log('✅ Git commit and tag created successfully', 'green');
  } catch (error) {
    log(`❌ Error creating Git commit: ${error.message}`, 'red');
    process.exit(1);
  }
}

function pushChanges() {
  log('🚀 Pushing changes to remote repository...', 'cyan');
  try {
    // Push commits
    execSync('git push origin main', { stdio: 'inherit' });
    
    // Push signed tags so the workflow runs with ref = tag
    execSync('git push origin --tags', { stdio: 'inherit' });

    log('✅ Commits and signed tags pushed to remote', 'green');
    log('🎯 GitHub Actions will now build using ref = tag', 'cyan');
  } catch (error) {
    log(`❌ Error pushing to remote: ${error.message}`, 'red');
    process.exit(1);
  }
}

async function main() {
  // Parse command line arguments
  const args = process.argv.slice(2);
  
  if (args.length === 0) {
    log('❌ No command provided', 'red');
    log('📖 Usage:', 'cyan');
    log('  npm run release patch                         # Increment patch version (1.0.0 -> 1.0.1)', 'yellow');
    log('  npm run release minor                         # Increment minor version (1.0.0 -> 1.1.0)', 'yellow');
    log('  npm run release major                         # Increment major version (1.0.0 -> 2.0.0)', 'yellow');
    log('  npm run release alpha <N>                     # Create alpha prerelease (e.g., alpha 1)', 'yellow');
    log('  npm run release beta <N>                      # Create beta prerelease of the CURRENT base version', 'yellow');
    log('  npm run release -- 1.0.0-beta.1              # Custom version (including prereleases)', 'yellow');
    log('  npm run release:push                          # Push latest commit and tags to trigger build', 'yellow');
    log('', 'reset');
    log('🧪 Release types:', 'cyan');
    log('  Alpha:         Experimental, requires "experimental updates" enabled (prerelease=true)', 'yellow');
    log('  Beta:          Public testing, requires "experimental updates" enabled (prerelease=true)', 'yellow');
    log('  Stable:        Production-ready, auto-installs (prerelease=false)', 'yellow');
    log('', 'reset');
    log('📋 Examples:', 'cyan');
    log('  npm run release alpha 1                       # Creates 0.0.9-alpha.1 (prerelease=true)', 'yellow');
    log('  npm run release beta 1                        # Creates 0.0.9-beta.1 (prerelease=true)', 'yellow');
    log('  npm run release -- 0.1.11-beta.2              # Beta of the NEXT version (beta N uses the current base)', 'yellow');
    process.exit(1);
  }

  const command = args[0];

  // Handle push command
  if (command === 'push' || process.argv.includes('--push')) {
    pushChanges();
    return;
  }

  // Handle alpha command (e.g., npm run release alpha 1)
  if (command === 'alpha') {
    const alphaNumber = args[1];
    if (!alphaNumber || !alphaNumber.match(/^\d+$/)) {
      log('❌ Alpha number is required', 'red');
      log('📖 Usage: npm run release alpha <N>', 'yellow');
      log('📋 Example: npm run release alpha 1  # Creates X.Y.Z-alpha.1', 'yellow');
      process.exit(1);
    }

    // Get current version
    const packageJson = JSON.parse(fs.readFileSync('package.json', 'utf8'));
    const currentVersion = packageJson.version;
    const baseVersion = currentVersion.split('-')[0];
    const [major, minor, patch] = baseVersion.split('.').map(Number);

    const newVersion = `${major}.${minor}.${patch}-alpha.${alphaNumber}`;

    log(`🧪 Creating alpha prerelease: ${currentVersion} → ${newVersion}`, 'cyan');
    log('ℹ️ Alpha releases require "experimental updates" enabled in the launcher', 'yellow');

    validateVersion(newVersion);
    updateVersion(newVersion, true); // isPrerelease = true for alpha
    await commitAndTag(newVersion, true);

    if (process.argv.includes('--push')) {
      pushChanges();
    } else {
      log('\n✅ Alpha release prepared successfully!', 'green');
      log('📋 Next steps:', 'cyan');
      log(`  1. Review the changes with: git log --oneline -5`, 'yellow');
      log(`  2. Push to trigger GitHub Actions: npm run release:push`, 'yellow');
      log(`  3. Monitor build progress at: https://github.com/${REPO_OWNER}/${REPO_NAME}/actions`, 'yellow');
    }
    return;
  }

  // Handle beta command (e.g., npm run release beta 1)
  if (command === 'beta') {
    const betaNumber = args[1];
    if (!betaNumber || !betaNumber.match(/^\d+$/)) {
      log('❌ Beta number is required', 'red');
      log('📖 Usage: npm run release beta <N>', 'yellow');
      process.exit(1);
    }

    // Always a prerelease: the stable channel skips any version with "beta" in it, so a
    // beta published as a regular release never reached anyone automatically
    const isPrerelease = true;

    // Get current version
    const packageJson = JSON.parse(fs.readFileSync('package.json', 'utf8'));
    const currentVersion = packageJson.version;
    const baseVersion = currentVersion.split('-')[0];
    const [major, minor, patch] = baseVersion.split('.').map(Number);

    const newVersion = `${major}.${minor}.${patch}-beta.${betaNumber}`;

    log(`🧪 Creating beta prerelease: ${currentVersion} → ${newVersion}`, 'cyan');
    log('ℹ️ Beta prerelease requires "experimental updates" enabled', 'yellow');
    if (!currentVersion.includes('-')) {
      log(`⚠️ ${newVersion} is OLDER than ${currentVersion}. For a beta of the next version use: npm run release -- <next>-beta.${betaNumber}`, 'yellow');
    }

    validateVersion(newVersion);
    updateVersion(newVersion, isPrerelease);
    await commitAndTag(newVersion, isPrerelease);

    if (process.argv.includes('--push')) {
      pushChanges();
    } else {
      log('\n✅ Beta release prepared successfully!', 'green');
      log('📋 Next steps:', 'cyan');
      log(`  1. Review the changes with: git log --oneline -5`, 'yellow');
      log(`  2. Push to trigger GitHub Actions: npm run release:push`, 'yellow');
      log(`  3. Monitor build progress at: https://github.com/${REPO_OWNER}/${REPO_NAME}/actions`, 'yellow');
    }
    return;
  }

  // Handle custom version (e.g., npm run release -- 1.0.0-beta.1)
  if (command.match(/^\d+\.\d+\.\d+/)) {
    const newVersion = command;
    const isPrerelease = newVersion.includes('-');
    
    log(`🚀 Creating ${isPrerelease ? 'pre-release' : 'release'}: ${newVersion}`, 'cyan');

    // Validate version
    validateVersion(newVersion);

    // Update version in files
    updateVersion(newVersion, isPrerelease);

    // Note: No need to update updater.json - GitHub Actions will generate latest.json automatically

    // Commit and tag
    await commitAndTag(newVersion, isPrerelease);

    // Push if --push flag is provided
    if (process.argv.includes('--push')) {
      pushChanges();
    } else {
      log('\n✅ Release prepared successfully!', 'green');
      log('📋 Next steps:', 'cyan');
      log(`  1. Review the changes with: git log --oneline -5`, 'yellow');
      log(`  2. Push to trigger GitHub Actions: npm run release:push`, 'yellow');
      log(`  3. Monitor build progress at: https://github.com/${REPO_OWNER}/${REPO_NAME}/actions`, 'yellow');
    }
    return;
  }

  // Handle version bump commands
  if (!['patch', 'minor', 'major'].includes(command)) {
    log(`❌ Invalid command: ${command}`, 'red');
    log('✅ Valid commands: patch, minor, major, alpha, beta, push, or custom version', 'yellow');
    process.exit(1);
  }

  try {
    // Get current version
    const packageJson = JSON.parse(fs.readFileSync('package.json', 'utf8'));
    const currentVersion = packageJson.version;
    
    // Extract base version (remove prerelease suffix if present)
    const baseVersion = currentVersion.split('-')[0];
    const [major, minor, patch] = baseVersion.split('.').map(Number);
    
    let newVersion;
    
    switch (command) {
      case 'patch':
        newVersion = `${major}.${minor}.${patch + 1}`;
        break;
      case 'minor':
        newVersion = `${major}.${minor + 1}.0`;
        break;
      case 'major':
        newVersion = `${major + 1}.0.0`;
        break;
    }

    log(`🚀 Creating ${command} release: ${currentVersion} → ${newVersion}`, 'cyan');

    // Validate version
    validateVersion(newVersion);

    // Update version in files
    updateVersion(newVersion, false);

    // Note: No need to update updater.json - GitHub Actions will generate latest.json automatically

    // Commit and tag
    await commitAndTag(newVersion, false);

    // Push if --push flag is provided
    if (process.argv.includes('--push')) {
      pushChanges();
    } else {
      log('\n✅ Release prepared successfully!', 'green');
      log('📋 Next steps:', 'cyan');
      log(`  1. Review the changes with: git log --oneline -5`, 'yellow');
      log(`  2. Push to trigger GitHub Actions: npm run release:push`, 'yellow');
      log(`  3. Monitor build progress at: https://github.com/${REPO_OWNER}/${REPO_NAME}/actions`, 'yellow');
    }

  } catch (error) {
    log(`❌ Release process failed: ${error.message}`, 'red');
    process.exit(1);
  }
}

// Execute main function
main().catch(error => {
  log(`❌ Unexpected error: ${error.message}`, 'red');
  process.exit(1);
}); 