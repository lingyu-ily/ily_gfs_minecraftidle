import { z } from 'zod';
import { axiosInstance } from '@/api/axios.ts';
import { parseFromApi, serializeForApi } from '@/lib/serialization/api-transform.ts';

const extensionPath = '/extensions/ily.gfs.minecraftidle/settings';
const adminPath = `/api/admin${extensionPath}`;

export const settingsSchema = z.object({
  idleMinutes: z.number().int().min(1).max(1440),
  eggUuids: z.array(z.uuid()),
});

const adminResponseSchema = z.object({
  settings: settingsSchema,
  eggs: z.array(z.object({ uuid: z.uuid(), name: z.string(), nestName: z.string() })),
});

const serverSettingsSchema = z.object({
  eligible: z.boolean(),
  enabled: z.boolean(),
  idleMinutes: settingsSchema.shape.idleMinutes,
});

export type AdminSettings = z.infer<typeof adminResponseSchema>;
export type ServerSettings = z.infer<typeof serverSettingsSchema>;

export async function getAdminSettings(signal: AbortSignal): Promise<AdminSettings> {
  const { data } = await axiosInstance.get(adminPath, { signal });
  return parseFromApi(adminResponseSchema, data);
}

export async function saveAdminSettings(settings: z.infer<typeof settingsSchema>) {
  const { data } = await axiosInstance.put(adminPath, serializeForApi(settingsSchema, settings));
  return parseFromApi(settingsSchema, data);
}

export async function getServerSettings(serverUuid: string, signal: AbortSignal): Promise<ServerSettings> {
  const { data } = await axiosInstance.get(`/api/client/servers/${serverUuid}${extensionPath}`, { signal });
  return parseFromApi(serverSettingsSchema, data);
}

export async function saveServerSettings(serverUuid: string, enabled: boolean): Promise<ServerSettings> {
  const { data } = await axiosInstance.put(`/api/client/servers/${serverUuid}${extensionPath}`, { enabled });
  return parseFromApi(serverSettingsSchema, data);
}
