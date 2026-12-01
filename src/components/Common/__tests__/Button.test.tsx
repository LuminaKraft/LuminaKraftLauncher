import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { Plus } from 'lucide-react';
import { Button } from '../Button';
import { IconButton } from '../IconButton';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }),
}));

describe('Button', () => {
  it('applies each variant', () => {
    const { rerender } = render(<Button type="button" variant="primary">x</Button>);
    expect(screen.getByRole('button').className).toContain('bg-primary');
    rerender(<Button type="button" variant="secondary">x</Button>);
    expect(screen.getByRole('button').className).toContain('bg-surface-raised');
    rerender(<Button type="button" variant="danger">x</Button>);
    expect(screen.getByRole('button').className).toContain('bg-danger-solid');
    rerender(<Button type="button" variant="ghost">x</Button>);
    expect(screen.getByRole('button').className).toContain('text-fg-secondary');
  });

  it('loading disables it, sets aria-busy and does not call onClick', () => {
    const onClick = vi.fn();
    render(<Button type="button" loading onClick={onClick}>Save</Button>);
    const button = screen.getByRole('button', { name: 'Save' });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute('aria-busy', 'true');
    fireEvent.click(button);
    expect(onClick).not.toHaveBeenCalled();
  });

  it('respects type', () => {
    render(<Button type="submit">Send</Button>);
    expect(screen.getByRole('button')).toHaveAttribute('type', 'submit');
  });
});

describe('IconButton', () => {
  it('uses label as aria-label and title, with a hidden icon', () => {
    const { container } = render(<IconButton label="Add" icon={Plus} />);
    const button = screen.getByRole('button', { name: 'Add' });
    expect(button).toHaveAttribute('title', 'Add');
    expect(button).toHaveAttribute('type', 'button');
    expect(container.querySelector('svg')).toHaveAttribute('aria-hidden', 'true');
  });
});
