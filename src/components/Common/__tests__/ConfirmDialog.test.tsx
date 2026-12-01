import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, act } from '@testing-library/react';
import { ConfirmDialog } from '../ConfirmDialog';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }),
}));

// Headless UI waits a frame before it starts listening for outside clicks
const nextFrame = () => act(() => new Promise((r) => requestAnimationFrame(() => r(undefined))));

describe('ConfirmDialog', () => {
  it('uses translated default labels and never closes by itself', () => {
    const onConfirm = vi.fn();
    render(<ConfirmDialog open title="T" message="M" variant="default" onConfirm={onConfirm} onCancel={() => {}} />);
    fireEvent.click(screen.getByRole('button', { name: 'common.confirm' }));
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('button', { name: 'common.cancel' })).toBeInTheDocument();
    expect(screen.getByRole('dialog')).toBeInTheDocument();
  });

  it('danger starts with focus on Cancel, and Esc calls onCancel', async () => {
    const onCancel = vi.fn();
    render(<ConfirmDialog open title="T" message="M" variant="danger" onConfirm={() => {}} onCancel={onCancel} />);
    await nextFrame();
    const cancel = screen.getByRole('button', { name: 'common.cancel' });
    expect(document.activeElement).toBe(cancel);
    fireEvent.keyDown(cancel, { key: 'Escape' });
    expect(onCancel).toHaveBeenCalledTimes(1);
  });
});
