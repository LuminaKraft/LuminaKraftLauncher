import type { ComponentType } from 'react';
import { Check } from 'lucide-react';
import { useTranslation } from 'react-i18next';

export interface PublishStep {
  id: number;
  title: string;
  icon: ComponentType<{ className?: string }>;
}

interface PublishStepperProps {
  steps: PublishStep[];
  currentStep: number;
}

/**
 * Wizard steps. Horizontal (compact) below the `xl` breakpoint, vertical list in the
 * side column on a maximized window.
 */
export function PublishStepper({ steps, currentStep }: PublishStepperProps) {
  const { t } = useTranslation();
  const progress = steps.length > 1 ? ((currentStep - 1) / (steps.length - 1)) * 100 : 0;

  return (
    <nav aria-label={t('publishModpack.steps.ariaLabel')}>
      {/* Horizontal: normal window */}
      <ol className="relative flex items-start justify-between xl:hidden">
        <div className="absolute left-5 right-5 top-4 h-0.5 bg-surface-raised" aria-hidden="true" />
        <div
          className="absolute left-5 top-4 h-0.5 bg-primary transition-all duration-300"
          style={{ width: `calc((100% - 2.5rem) * ${progress / 100})` }}
          aria-hidden="true"
        />
        {steps.map((step) => {
          const isCompleted = currentStep > step.id;
          const isCurrent = currentStep === step.id;
          return (
            <li
              key={step.id}
              aria-current={isCurrent ? 'step' : undefined}
              className="relative z-10 flex flex-1 flex-col items-center gap-1 first:items-start last:items-end"
            >
              <span
                className={`flex h-8 w-8 items-center justify-center rounded-full border-2 transition-colors ${isCurrent || isCompleted
                  ? 'border-primary bg-primary text-fg'
                  : 'border-line-strong bg-surface text-fg-muted'
                  }`}
              >
                {isCompleted ? <Check className="h-4 w-4" aria-hidden="true" /> : <step.icon className="h-4 w-4" aria-hidden="true" />}
              </span>
              <span className={`text-xs font-medium ${isCurrent ? 'text-accent' : 'text-fg-muted'}`}>{step.title}</span>
            </li>
          );
        })}
      </ol>

      {/* Vertical: maximized window */}
      <ol className="hidden xl:flex xl:flex-col xl:gap-1">
        {steps.map((step) => {
          const isCompleted = currentStep > step.id;
          const isCurrent = currentStep === step.id;
          return (
            <li
              key={step.id}
              aria-current={isCurrent ? 'step' : undefined}
              className={`flex items-center gap-3 rounded-lg px-3 py-2 ${isCurrent ? 'bg-surface-raised' : ''}`}
            >
              <span
                className={`flex h-8 w-8 flex-shrink-0 items-center justify-center rounded-full border-2 ${isCurrent || isCompleted
                  ? 'border-primary bg-primary text-fg'
                  : 'border-line-strong bg-surface text-fg-muted'
                  }`}
              >
                {isCompleted ? <Check className="h-4 w-4" aria-hidden="true" /> : <step.icon className="h-4 w-4" aria-hidden="true" />}
              </span>
              <span className={`text-sm font-medium ${isCurrent ? 'text-fg' : isCompleted ? 'text-fg-secondary' : 'text-fg-muted'}`}>
                {step.title}
              </span>
            </li>
          );
        })}
      </ol>
    </nav>
  );
}

export default PublishStepper;
