import { faPowerOff } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { Text } from '@mantine/core';
import { useEffect, useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import TitleCard from '@/elements/data-display/TitleCard.tsx';
import Switch from '@/elements/input/Switch.tsx';
import Group from '@/elements/layout/Group.tsx';
import Stack from '@/elements/layout/Stack.tsx';
import { useServerCan } from '@/plugins/usePermissions.ts';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useServerStore } from '@/stores/server.ts';
import { getServerSettings, saveServerSettings, type ServerSettings } from './api.ts';
import { useIdleTranslations } from './translations.ts';

function SettingsCard({ serverUuid }: { serverUuid: string }) {
  const { t } = useIdleTranslations();
  const { addToast } = useToast();
  const canChange = useServerCan(['settings.minecraft-idle', 'control.stop'], false);
  const [settings, setSettings] = useState<ServerSettings>();
  const [enabled, setEnabled] = useState(true);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    const request = new AbortController();
    getServerSettings(serverUuid, request.signal)
      .then((loaded) => {
        setSettings(loaded);
        setEnabled(loaded.enabled);
      })
      .catch((error) => {
        if (!request.signal.aborted) addToast(httpErrorToHuman(error), 'error');
      });
    return () => request.abort();
  }, [serverUuid, addToast]);

  const submit = async () => {
    setSaving(true);
    try {
      const saved = await saveServerSettings(serverUuid, enabled);
      setSettings(saved);
      setEnabled(saved.enabled);
      addToast(t('saved', {}), 'success');
    } catch (error) {
      addToast(httpErrorToHuman(error), 'error');
    } finally {
      setSaving(false);
    }
  };

  if (!settings?.eligible) return null;

  return (
    <TitleCard title={t('title', {})} icon={<FontAwesomeIcon icon={faPowerOff} />} className='h-full order-55'>
      <form onSubmit={(event) => { event.preventDefault(); void submit(); }} className='h-full'>
        <Stack h='100%'>
          <Switch
            label={t('server.enabled', {})}
            description={t('server.delay', { minutes: settings.idleMinutes })}
            checked={enabled}
            disabled={!canChange || saving}
            onChange={(event) => setEnabled(event.currentTarget.checked)}
          />
          {canChange ? (
            <Group mt='auto'>
              <Button type='submit' loading={saving} disabled={enabled === settings.enabled}>
                {t('save', {})}
              </Button>
            </Group>
          ) : <Text size='sm' c='dimmed'>{t('server.permission', {})}</Text>}
        </Stack>
      </form>
    </TitleCard>
  );
}

export default function ServerSettingsCard() {
  const { uuid } = useServerStore((state) => state.server);
  return <SettingsCard key={uuid} serverUuid={uuid} />;
}
