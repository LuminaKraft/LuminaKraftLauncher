import js from '@eslint/js';
import react from 'eslint-plugin-react';
import tseslint from '@typescript-eslint/eslint-plugin';
import tsParser from '@typescript-eslint/parser';
import globals from 'globals';

// Design guardrails (docs/design/diseno-visual.md §8.2). Pre-existing hits are
// recorded in eslint-suppressions.json (`eslint --suppress-all`); only new ones fail.
const designRules = [
  {
    selector: "Literal[value=/\\bz-\\[/], TemplateElement[value.raw=/\\bz-\\[/]",
    message: 'Usa la escala de capas (z-sticky, z-dropdown, z-modal, z-toast), no z-[…]. Ver diseno-visual.md §2.5.',
  },
  {
    selector: "Property[key.name='zIndex']",
    message: 'Usa la escala de capas en className, no zIndex en style. Ver diseno-visual.md §2.5.',
  },
  {
    selector: "Literal[value=/#[0-9a-fA-F]{3}(?:[0-9a-fA-F]{3})?(?:[0-9a-fA-F]{2})?\\b/], TemplateElement[value.raw=/#[0-9a-fA-F]{3}(?:[0-9a-fA-F]{3})?(?:[0-9a-fA-F]{2})?\\b/]",
    message: 'Nada de colores hex en componentes: usa un token de tailwind.config.js. Ver diseno-visual.md §2.2.',
  },
  {
    selector: "LogicalExpression[operator='||'][left.type='CallExpression'][left.callee.name='t']",
    message: "t() devuelve la clave si falta, así que la alternativa nunca se usa: añade la clave en es y en. Ver diseno-visual.md §5.1.",
  },
  {
    selector: "CallExpression[callee.name='t'][arguments.1.type='Literal']",
    message: 'Sin texto por defecto en t(): sale igual en los dos idiomas. Añade la clave. Ver diseno-visual.md §5.1.',
  },
  {
    selector: [
      "CallExpression:matches([callee.object.name='toast'], [callee.name='toast']) > MemberExpression[property.name='message']",
      "CallExpression:matches([callee.object.name='toast'], [callee.name='toast']) > :matches(ConditionalExpression, LogicalExpression) > MemberExpression[property.name='message']",
      "CallExpression:matches([callee.object.name='toast'], [callee.name='toast']) > CallExpression[callee.name='String']",
    ].join(', '),
    message: 'Un toast no muestra el error técnico sin procesar: usa una clave de traducción. Ver diseno-visual.md §5.4.',
  },
  {
    selector: "JSXText[value=/[A-Za-zÁÉÍÓÚáéíóúÑñ]{2,}/]",
    message: 'Texto visible fijo: usa t(\'clave\') con la clave en es y en. Ver diseno-visual.md §5.1.',
  },
  {
    selector: "JSXAttribute[name.name=/^(placeholder|title|alt|aria-label)$/] > Literal[value=/[A-Za-zÁÉÍÓÚáéíóúÑñ]{2,}/]",
    message: 'Texto visible fijo en un atributo: usa t(\'clave\'). Ver diseno-visual.md §5.1.',
  },
];

export default [
  js.configs.recommended,
  {
    files: ['**/*.ts', '**/*.tsx'],
    languageOptions: {
      parser: tsParser,
      parserOptions: {
        ecmaVersion: 'latest',
        sourceType: 'module',
        ecmaFeatures: { jsx: true },
      },
      globals: {
        ...globals.browser,
        ...globals.es2021,
        ...globals.node,
      },
    },
    plugins: { '@typescript-eslint': tseslint, react },
    rules: {
      'react/react-in-jsx-scope': 'off',
      '@typescript-eslint/no-unused-vars': ['warn', { 
        argsIgnorePattern: '^_',
        varsIgnorePattern: '^_',
        caughtErrorsIgnorePattern: '^_'
      }],
      'no-unused-vars': ['warn', { 
        argsIgnorePattern: '^_',
        varsIgnorePattern: '^_',
        caughtErrorsIgnorePattern: '^_'
      }],
      'no-case-declarations': 'off',
    },
    settings: {
      react: { version: 'detect' },
    },
  },
  {
    files: ['src/**/*.ts', 'src/**/*.tsx'],
    ignores: ['src/**/__tests__/**', 'src/**/*.test.*', 'src/test/**'],
    rules: {
      'no-restricted-syntax': ['error', ...designRules],
    },
  },
  {
    // Pixel art of Steve's head: these hex values are image data, not UI colors.
    files: ['src/components/PlayerHeadLoader.tsx'],
    rules: {
      'no-restricted-syntax': ['error', ...designRules.filter((r) => !r.message.startsWith('Nada de colores hex'))],
    },
  },
  {
    ignores: ['dist/**', 'node_modules/**', 'src-tauri/**', 'scripts/**'],
  },
]; 