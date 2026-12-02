import React from 'react';

/** What the control must receive so the label, hint and error are tied to it */
export interface FormFieldControl {
  id: string;
  'aria-describedby'?: string;
  'aria-invalid'?: true;
}

export interface FormFieldProps {
  /** Visible label text; it is also the control's accessible name */
  label: React.ReactNode;
  /** Receives the props to spread on the input, textarea or select */
  children: (_control: FormFieldControl) => React.ReactNode;
  /** Extra line under the control (e.g. "12/50"), announced with the control */
  hint?: React.ReactNode;
  /** Error under the control; it makes the control `aria-invalid` */
  error?: React.ReactNode;
  /** md: regular fields. sm: fields inside a card within a card */
  size?: 'md' | 'sm';
  /** Classes of the wrapper, e.g. `md:col-span-2` */
  className?: string;
  /** Replaces the label classes when a form needs another size or spacing */
  labelClassName?: string;
}

const LABEL_SIZES = {
  md: 'text-sm text-fg-secondary',
  sm: 'text-xs text-fg-muted',
};

/**
 * A label tied to its control. Without the `for`/`id` pair a screen reader does not
 * announce the field and clicking the label does not focus it (accessibility audit, P1).
 * Usage: <FormField label={name}>{(field) => <input {...field} className="..." />}</FormField>
 */
export function FormField({ label, children, hint, error, size = 'md', className, labelClassName }: FormFieldProps) {
  const id = React.useId();
  const hintId = `${id}-hint`;
  const errorId = `${id}-error`;
  const describedBy = [hint ? hintId : null, error ? errorId : null].filter(Boolean).join(' ');

  const control: FormFieldControl = { id };
  if (describedBy) control['aria-describedby'] = describedBy;
  if (error) control['aria-invalid'] = true;

  return (
    <div className={className}>
      <label htmlFor={id} className={labelClassName ?? `block font-medium mb-1 ${LABEL_SIZES[size]}`}>{label}</label>
      {children(control)}
      {hint && <p id={hintId} className="text-xs text-fg-muted mt-1">{hint}</p>}
      {error && <p id={errorId} role="alert" className="text-xs text-danger mt-1">{error}</p>}
    </div>
  );
}

export default FormField;
