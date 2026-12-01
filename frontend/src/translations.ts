import { defineTranslations } from 'shared';

const translations = defineTranslations({
  items: {},
  translations: {
    title: 'Minecraft Idle Shutdown',
    loading: 'Loading settings…',
    save: 'Save',
    saved: 'Settings saved.',
    admin: {
      delay: 'Idle time (minutes)',
      range: 'Enter a whole number from 1 to 1440.',
      eggs: 'Minecraft Java Eggs',
      eggHint: 'Servers using the selected Eggs are enabled by default. Clear the selection to pause idle shutdown for all servers.',
      removedEggs: 'Removed Eggs',
      removedHint: 'Remove deleted Eggs from the selection to save.',
    },
    server: {
      enabled: 'Shut down automatically when empty',
      delay: 'The server shuts down after {minutes} minutes with no players detected.',
      permission: 'You need the idle shutdown and stop permissions to change this setting.',
    },
  },
});

export const useIdleTranslations = translations.useTranslations.bind(translations);
export default translations;
