import js from '@eslint/js'
import prettier from 'eslint-config-prettier'
import { defineConfig, globalIgnores } from 'eslint/config'
import tseslint from 'typescript-eslint'

export default defineConfig(
  globalIgnores(['out/', 'dist/', 'test-results/', 'playwright-report/']),
  js.configs.recommended,
  {
    files: ['**/*.ts'],
    extends: [tseslint.configs.strictTypeChecked],
    languageOptions: {
      parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname },
    },
    rules: {
      // Taking a field out of an object with `const { field, ...rest }` is not a mistake.
      '@typescript-eslint/no-unused-vars': ['error', { ignoreRestSiblings: true }],
    },
  },
  {
    files: ['src/renderer/ui/bms/**/*.ts'],
    rules: {
      'no-restricted-imports': [
        'error',
        {
          patterns: [
            {
              group: ['**/state', '**/state/**', '**/shared/api', '**/scene/**'],
              message: 'The BMS screens show only what the BMS knows. Read it from BmsFeed.',
            },
          ],
        },
      ],
    },
  },
  {
    files: ['src/renderer/scene/**/*.ts', 'trial/page/**/*.ts'],
    rules: {
      // The types of Three.js call its shader nodes classes, but its functions give back other objects.
      '@typescript-eslint/no-unsafe-class-instance-assignment': 'off',
    },
  },
  prettier,
)
