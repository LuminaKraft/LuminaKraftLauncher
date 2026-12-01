import { describe, it, expect, vi } from 'vitest';
import { useState } from 'react';
import { render, screen, fireEvent, act, waitFor } from '@testing-library/react';
import { Modal, type ModalDismiss, TOASTER_CLASS } from '../Modal';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }),
}));

// Headless UI waits a frame before it starts listening for outside clicks
const nextFrame = () => act(() => new Promise((r) => requestAnimationFrame(() => r(undefined))));

function ModalHarness({ dismiss, onClose }: { dismiss: ModalDismiss; onClose: () => void }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" onClick={() => setOpen(true)}>open</button>
      <div className={TOASTER_CLASS}><button type="button">toast</button></div>
      <Modal
        open={open}
        dismiss={dismiss}
        title="Title"
        onClose={() => { onClose(); setOpen(false); }}
      >
        <button type="button">inside</button>
      </Modal>
    </>
  );
}

describe('Modal', () => {
  it('is a modal dialog named by its title', () => {
    render(<Modal open dismiss="any" title="Hello" onClose={() => {}}>body</Modal>);
    const dialog = screen.getByRole('dialog', { name: 'Hello' });
    expect(dialog).toHaveAttribute('aria-modal', 'true');
  });

  it('any: Esc and click outside close it, clicking a toast does not, focus goes back', async () => {
    const onClose = vi.fn();
    render(<ModalHarness dismiss="any" onClose={onClose} />);
    const opener = screen.getByText('open');
    opener.focus();
    fireEvent.click(opener);
    await nextFrame();

    const toast = screen.getByText('toast');
    fireEvent.pointerDown(toast);
    fireEvent.mouseDown(toast);
    fireEvent.pointerUp(toast);
    fireEvent.click(toast);
    expect(onClose).not.toHaveBeenCalled();

    fireEvent.keyDown(screen.getByText('inside'), { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
    await nextFrame();
    await waitFor(() => expect(document.activeElement).toBe(opener));

    fireEvent.click(opener);
    await nextFrame();
    fireEvent.pointerDown(document.body);
    fireEvent.mouseDown(document.body);
    fireEvent.pointerUp(document.body);
    fireEvent.click(document.body);
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it('explicit: Esc and X close it, click outside does not', async () => {
    const onClose = vi.fn();
    render(<ModalHarness dismiss="explicit" onClose={onClose} />);
    fireEvent.click(screen.getByText('open'));
    await nextFrame();

    fireEvent.pointerDown(document.body);
    fireEvent.mouseDown(document.body);
    fireEvent.click(document.body);
    expect(onClose).not.toHaveBeenCalled();

    fireEvent.keyDown(screen.getByText('inside'), { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByText('open'));
    await nextFrame();
    fireEvent.click(screen.getByRole('button', { name: 'common.close' }));
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it('none: nothing closes it and there is no X', async () => {
    const onClose = vi.fn();
    render(<ModalHarness dismiss="none" onClose={onClose} />);
    fireEvent.click(screen.getByText('open'));
    await nextFrame();

    expect(screen.queryByRole('button', { name: 'common.close' })).not.toBeInTheDocument();
    fireEvent.keyDown(screen.getByText('inside'), { key: 'Escape' });
    fireEvent.pointerDown(document.body);
    fireEvent.mouseDown(document.body);
    fireEvent.click(document.body);
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole('dialog')).toBeInTheDocument();
  });
});
