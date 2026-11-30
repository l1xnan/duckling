import {
  Code2Icon,
  Columns3Icon,
  DatabaseIcon,
  FilesIcon,
  LayoutGridIcon,
  SearchIcon,
  TableIcon,
} from 'lucide-react';

export function tabListsFiles(tab: { type: string; files?: boolean }) {
  return tab.type === 'schema' && Boolean(tab.files);
}

export const TabTypeIcon = ({
  type,
  files,
  ...props
}: { type: string; files?: boolean } & React.ComponentProps<typeof SearchIcon>) =>
  type == 'search' ? (
    <SearchIcon {...props} />
  ) : type == 'editor' ? (
    <Code2Icon {...props} />
  ) : type == 'pivot' ? (
    <LayoutGridIcon {...props} />
  ) : type == 'column' ? (
    <Columns3Icon {...props} />
  ) : type == 'schema' && files ? (
    <FilesIcon {...props} />
  ) : type == 'schema' ? (
    <DatabaseIcon {...props} />
  ) : (
    <TableIcon {...props} />
  );
