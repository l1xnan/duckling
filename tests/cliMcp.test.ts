import { describe, expect, it } from 'vitest';

import { buildMcpServerConfig } from '@/lib/cliMcp';

describe('buildMcpServerConfig', () => {
  it('uses the duckling command when it is already on PATH', () => {
    expect(JSON.parse(buildMcpServerConfig('duckling'))).toEqual({
      mcpServers: {
        duckling: {
          command: 'duckling',
          args: ['mcp'],
        },
      },
    });
  });

  it('keeps an absolute executable path for MCP clients', () => {
    const command =
      '/Applications/Duckling.app/Contents/MacOS/duckling';
    expect(JSON.parse(buildMcpServerConfig(command)).mcpServers.duckling.command).toBe(
      command,
    );
  });
});
