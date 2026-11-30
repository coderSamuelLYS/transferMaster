import { ArrowDownToLine, ArrowUpFromLine } from 'lucide-react';

interface RoleSelectProps {
  onSelectRole: (role: 'sender' | 'receiver') => void;
}

export function RoleSelect({ onSelectRole }: RoleSelectProps) {
  return (
    <div className="flex h-full flex-col items-center justify-center px-8">
      <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
        选择本机角色
      </h1>

      <div className="mt-8 grid w-full max-w-[580px] grid-cols-2 gap-4">
        <button
          type="button"
          onClick={() => onSelectRole('sender')}
          className="group flex flex-col items-start rounded-2xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] p-6 text-left transition-all duration-150 hover:-translate-y-0.5 hover:border-zinc-400 dark:hover:border-zinc-600 active:scale-[0.98]"
        >
          <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-zinc-100 dark:bg-zinc-800/80 text-zinc-900 dark:text-zinc-100 transition-colors group-hover:bg-zinc-900 group-hover:text-white dark:group-hover:bg-zinc-100 dark:group-hover:text-zinc-900">
            <ArrowUpFromLine className="h-5 w-5" />
          </div>
          <div className="mt-5 text-[17px] font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
            我是旧电脑
          </div>
          <div className="mt-1 text-[13px] text-zinc-500 dark:text-zinc-400">
            选择并发送本机数据
          </div>
        </button>

        <button
          type="button"
          onClick={() => onSelectRole('receiver')}
          className="group flex flex-col items-start rounded-2xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] p-6 text-left transition-all duration-150 hover:-translate-y-0.5 hover:border-zinc-400 dark:hover:border-zinc-600 active:scale-[0.98]"
        >
          <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-zinc-100 dark:bg-zinc-800/80 text-zinc-900 dark:text-zinc-100 transition-colors group-hover:bg-zinc-900 group-hover:text-white dark:group-hover:bg-zinc-100 dark:group-hover:text-zinc-900">
            <ArrowDownToLine className="h-5 w-5" />
          </div>
          <div className="mt-5 text-[17px] font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
            我是新电脑
          </div>
          <div className="mt-1 text-[13px] text-zinc-500 dark:text-zinc-400">
            连接旧电脑并接收数据
          </div>
        </button>
      </div>
    </div>
  );
}
