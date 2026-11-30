import { describe, it, expect } from 'vitest';
import { classifyProtectedPath, normalizeProtectedPath } from '../protectedPaths';

describe('classifyProtectedPath', () => {
  it('blocks folders and files the game changes while playing', () => {
    for (const p of ['config', 'config/', 'saves/world', 'Logs', 'options.txt', 'servers.dat', 'mods', 'journeymap/data']) {
      expect(classifyProtectedPath(p)).toBe('blocked');
    }
  });

  it('blocks unsafe paths', () => {
    for (const p of ['', '.', '../x', 'kubejs/../../x', '/etc', 'C:\\Windows', 'a//b']) {
      expect(classifyProtectedPath(p)).toBe('blocked');
    }
  });

  it('allows static folders and warns about single config files', () => {
    expect(classifyProtectedPath('kubejs/server_scripts')).toBe('ok');
    expect(classifyProtectedPath('defaultconfigs')).toBe('ok');
    expect(classifyProtectedPath('config/mymod.json')).toBe('risky');
  });

  it('normalises like the Rust side', () => {
    expect(normalizeProtectedPath(' .\\kubejs\\server_scripts\\ ')).toBe('kubejs/server_scripts');
  });
});
