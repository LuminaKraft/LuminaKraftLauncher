import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { ErrorMessage } from '../ErrorMessage';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }),
}));

describe('ErrorMessage', () => {
  it('is an alert with hidden details and a working retry', () => {
    const onRetry = vi.fn();
    render(<ErrorMessage title="Failed" details="stack trace" onRetry={onRetry} />);
    expect(screen.getByRole('alert')).toHaveTextContent('Failed');
    expect(screen.queryByText('stack trace')).not.toBeInTheDocument();
    fireEvent.click(screen.getByText('common.showDetails'));
    expect(screen.getByText('stack trace')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'common.retry' }));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });
});
