import { useMemo, useState } from 'react';

import type { SimpleTableProps } from '@/components/tables/CanvasTable';
import { TanStackDataTable } from '@/components/tables/TanStackDataTable';
import { schemaFromRecords, sortRecords } from '@/components/tables/simpleRecords';
import type { OrderByType } from '@/stores/dataset';

export function DomSimpleTable({
  data,
  hiddenColumns,
  setHiddenColumns,
  fieldFormatters,
  onOpenTable,
  onFilterByValue,
  filterField,
  dialect,
}: SimpleTableProps) {
  const [orderBy, setOrderBy] = useState<OrderByType>();
  const schema = useMemo(() => schemaFromRecords(data), [data]);
  const rows = useMemo(() => sortRecords(data, orderBy), [data, orderBy]);

  return (
    <div className="h-full min-h-0 w-full min-w-0 overflow-hidden">
      <TanStackDataTable
        data={rows}
        schema={schema}
        hiddenColumns={hiddenColumns ?? {}}
        setHiddenColumns={setHiddenColumns ?? (() => {})}
        columnHiding={Boolean(setHiddenColumns)}
        fieldFormatters={fieldFormatters}
        orderBy={orderBy}
        onOrderByColumn={(name, options) => {
          if (options?.clear) {
            setOrderBy(undefined);
            return;
          }
          setOrderBy({ name, desc: Boolean(options?.desc) });
        }}
        onOpenTable={onOpenTable}
        filterField={filterField}
        dialect={dialect}
        onFilterRow={onFilterByValue}
      />
    </div>
  );
}
