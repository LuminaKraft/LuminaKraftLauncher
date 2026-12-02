import { describe, it, expect } from 'vitest';
import { render, screen } from '@testing-library/react';
import { FormField } from '../FormField';

describe('FormField', () => {
  it('gives the control the label as its accessible name', () => {
    render(<FormField label="Name">{(field) => <input {...field} />}</FormField>);
    expect(screen.getByLabelText('Name')).toBeInstanceOf(HTMLInputElement);
  });

  it('points the label at the control, so clicking the label focuses it', () => {
    // jsdom does not move focus on a label click, so check the for/id pair the browser uses
    render(<FormField label="Notes">{(field) => <textarea {...field} />}</FormField>);
    const label = screen.getByText('Notes') as HTMLLabelElement;
    expect(label.htmlFor).toBe(screen.getByLabelText('Notes').id);
    expect(label.htmlFor).not.toBe('');
  });

  it('uses a different id for every field so repeated rows do not clash', () => {
    render(
      <>
        <FormField label="Title">{(field) => <input {...field} />}</FormField>
        <FormField label="Title">{(field) => <input {...field} />}</FormField>
      </>,
    );
    const [first, second] = screen.getAllByLabelText('Title');
    expect(first.id).not.toBe(second.id);
  });

  it('ties the hint to the control and leaves aria-describedby out when there is none', () => {
    const { rerender } = render(
      <FormField label="Short" hint="3/50">{(field) => <input {...field} />}</FormField>,
    );
    expect(screen.getByLabelText('Short')).toHaveAccessibleDescription('3/50');

    rerender(<FormField label="Short">{(field) => <input {...field} />}</FormField>);
    expect(screen.getByLabelText('Short')).not.toHaveAttribute('aria-describedby');
  });

  it('marks the control invalid and announces the error', () => {
    render(<FormField label="Version" error="Required">{(field) => <input {...field} />}</FormField>);
    const input = screen.getByLabelText('Version');
    expect(input).toHaveAttribute('aria-invalid', 'true');
    expect(input).toHaveAccessibleDescription('Required');
    expect(screen.getByRole('alert')).toHaveTextContent('Required');
  });

  it('lets a form replace the label classes', () => {
    render(<FormField label="Name" labelClassName="block mb-2">{(field) => <input {...field} />}</FormField>);
    expect(screen.getByText('Name')).toHaveClass('block', 'mb-2');
    expect(screen.getByText('Name')).not.toHaveClass('text-sm');
  });

  it('applies the wrapper class', () => {
    const { container } = render(
      <FormField label="Icon" className="md:col-span-2">{(field) => <input {...field} />}</FormField>,
    );
    expect(container.firstElementChild).toHaveClass('md:col-span-2');
  });
});
