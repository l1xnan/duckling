export function buildMcpServerConfig(command: string): string {
  return JSON.stringify(
    {
      mcpServers: {
        duckling: {
          command,
          args: ['mcp'],
        },
      },
    },
    null,
    2,
  );
}
