import { faPowerOff } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { Extension, type ExtensionContext } from 'shared';
import AdminSettingsPage from './AdminSettingsPage.tsx';
import ServerSettingsCard from './ServerSettingsCard.tsx';

class MinecraftIdleExtension extends Extension {
  public cardConfigurationPage = AdminSettingsPage;
  public cardIcon = <FontAwesomeIcon icon={faPowerOff} />;

  public initialize(ctx: ExtensionContext): void {
    ctx.extensionRegistry.pages.server.settings.settingContainers.appendComponent(ServerSettingsCard);
  }
}

export default new MinecraftIdleExtension();
