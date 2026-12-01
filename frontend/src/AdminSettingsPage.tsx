import { Alert, Text } from '@mantine/core';
import { useEffect, useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import TitleCard from '@/elements/data-display/TitleCard.tsx';
import MultiSelect from '@/elements/input/MultiSelect.tsx';
import NumberInput from '@/elements/input/NumberInput.tsx';
import Group from '@/elements/layout/Group.tsx';
import Stack from '@/elements/layout/Stack.tsx';
import { useToast } from '@/providers/ToastProvider.tsx';
import { type AdminSettings, getAdminSettings, saveAdminSettings, settingsSchema } from './api.ts';
import { useIdleTranslations } from './translations.ts';

export default function AdminSettingsPage() {
  const { t } = useIdleTranslations();
  const { addToast } = useToast();
  const [config, setConfig] = useState<AdminSettings>();
  const [idleMinutes, setIdleMinutes] = useState<number | string>('');
  const [eggUuids, setEggUuids] = useState<string[]>([]);
  const [error, setError] = useState<string>();
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    const request = new AbortController();
    getAdminSettings(request.signal)
      .then((loaded) => {
        setConfig(loaded);
        setIdleMinutes(loaded.settings.idleMinutes);
        setEggUuids(loaded.settings.eggUuids);
      })
      .catch((error) => {
        if (!request.signal.aborted) setError(httpErrorToHuman(error));
      });
    return () => request.abort();
  }, []);

  const groups = new Map<string, { label: string; value: string }[]>();
  const available = new Set<string>();
  for (const egg of config?.eggs ?? []) {
    const items = groups.get(egg.nestName) ?? [];
    items.push({ value: egg.uuid, label: egg.name });
    groups.set(egg.nestName, items);
    available.add(egg.uuid);
  }
  const eggOptions = Array.from(groups, ([group, items]) => ({ group, items }));
  const removed = eggUuids.filter((uuid) => !available.has(uuid));
  if (removed.length) {
    eggOptions.push({ group: t('admin.removedEggs', {}), items: removed.map((uuid) => ({ value: uuid, label: uuid })) });
  }
  const canSave = settingsSchema.safeParse({ idleMinutes, eggUuids });

  const submit = async () => {
    if (!canSave.success || removed.length) return;
    setSaving(true);
    try {
      const saved = await saveAdminSettings(canSave.data);
      setIdleMinutes(saved.idleMinutes);
      setEggUuids(saved.eggUuids);
      addToast(t('saved', {}), 'success');
    } catch (error) {
      addToast(httpErrorToHuman(error), 'error');
    } finally {
      setSaving(false);
    }
  };

  return (
    <TitleCard title={t('title', {})}>
      {error && <Alert color='red'>{error}</Alert>}
      {!error && !config && <Text role='status'>{t('loading', {})}</Text>}
      {config && (
        <form onSubmit={(event) => { event.preventDefault(); void submit(); }}>
          <Stack>
            <NumberInput
              label={t('admin.delay', {})}
              description={t('admin.range', {})}
              min={1}
              max={1440}
              allowDecimal={false}
              clampBehavior='none'
              value={idleMinutes}
              onChange={setIdleMinutes}
              disabled={saving}
            />
            <MultiSelect
              label={t('admin.eggs', {})}
              description={t('admin.eggHint', {})}
              error={removed.length ? t('admin.removedHint', {}) : undefined}
              data={eggOptions}
              value={eggUuids}
              onChange={setEggUuids}
              disabled={saving}
              searchable
              clearable
            />
            <Group>
              <Button type='submit' loading={saving} disabled={!canSave.success || removed.length > 0}>
                {t('save', {})}
              </Button>
            </Group>
          </Stack>
        </form>
      )}
    </TitleCard>
  );
}
