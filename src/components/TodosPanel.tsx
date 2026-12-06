import { t, useTranslation } from "../i18n";
import { useState } from "react";
import { Check, CornerDownRight, ListChecks, Plus, Sparkles, X } from "lucide-react";
import { MAX_TODO_LENGTH, MAX_TODOS, sortedTodos, todoProgress } from "../wellness";
import type { useTodos } from "../hooks/useWellness";
import "./QuickPanel.css";

type Todos = ReturnType<typeof useTodos>;

/** Today's to-do list; unfinished items from earlier days are marked as carried over. */
export function TodosPanel({ todos }: { todos: Todos }) {
	useTranslation();
	const [draft, setDraft] = useState("");
	const { done, total } = todoProgress(todos.state);
	const items = sortedTodos(todos.state.items);
	const full = total >= MAX_TODOS;
	const allDone = total > 0 && done === total;

	const submit = () => {
		if (!draft.trim() || full) return;
		todos.add(draft);
		setDraft("");
	};

	return (
		<div className="qp td" onClick={(e) => e.stopPropagation()}>
			<div className="qp-header">
				<span className="qp-row-icon bh-title-icon td-title-icon">
					<ListChecks />
				</span>
				<span className="qp-title">{t("ui.todosPanel.title")}</span>
				{done > 0 ? (
					<button className="td-clear" onClick={todos.clearDone}>
						{t("ui.todosPanel.clearDone")}
					</button>
				) : null}
				{total > 0 ? (
					<span className={`td-count ${allDone ? "all" : ""}`}>{`${done}/${total}`}</span>
				) : null}
			</div>
			{total > 0 ? (
				<div className="td-progress" aria-hidden="true">
					<span style={{ width: `${(done / total) * 100}%` }} className={allDone ? "all" : ""} />
				</div>
			) : null}
			<div className="qp-body td-body">
				<form
					className="td-add"
					onSubmit={(e) => {
						e.preventDefault();
						submit();
					}}
				>
					<input
						value={draft}
						maxLength={MAX_TODO_LENGTH}
						disabled={full}
						placeholder={full ? t("ui.todosPanel.listFull") : t("ui.todosPanel.placeholder")}
						onChange={(e) => setDraft(e.target.value)}
						onKeyDown={(e) => e.stopPropagation()}
					/>
					<button
						type="submit"
						disabled={!draft.trim() || full}
						aria-label={t("ui.todosPanel.add")}
					>
						<Plus />
					</button>
				</form>

				{items.length === 0 ? (
					<div className="td-empty">
						<span className="td-empty-icon">
							<ListChecks />
						</span>
						{t("ui.todosPanel.empty")}
					</div>
				) : (
					<ul className="td-list">
						{allDone ? (
							<li className="td-celebrate">
								<Sparkles />
								{t("ui.todosPanel.allDone")}
							</li>
						) : null}
						{items.map((item) => (
							<li key={item.id} className={`td-item ${item.done ? "done" : ""}`}>
								<button
									className="td-check"
									role="checkbox"
									aria-checked={item.done}
									aria-label={item.text}
									onClick={() => todos.toggle(item.id)}
								>
									<Check />
								</button>
								<span className="td-text" title={item.text}>
									{item.text}
								</span>
								{item.carried && !item.done ? (
									<span className="td-carried" title={t("ui.todosPanel.carried")}>
										<CornerDownRight />
										{t("ui.todosPanel.carriedShort")}
									</span>
								) : null}
								<button
									className="td-remove"
									title={t("ui.todosPanel.remove")}
									aria-label={t("ui.todosPanel.remove")}
									onClick={() => todos.remove(item.id)}
								>
									<X />
								</button>
							</li>
						))}
					</ul>
				)}
			</div>
		</div>
	);
}
