// The blocks of a page as elements. Its text is never read as HTML.
import { h, type FunctionalComponent, type VNode } from "vue";

import { addressText } from "../strings";
import { webLink } from "../url";
import { plain, type Block, type Inline } from "./markdown";
import { follow, type Place } from "./pages";

interface Props {
  blocks: Block[];
  /** The page the blocks come from: its links are relative. */
  page: string;
  /** Comes before the identifiers of the headings: the section and the panel may both be there. */
  prefix: string;
  /** The level of the title above. */
  under: number;
  /** The address of a page in the application. */
  address: (to: Place) => string;
  /** Names a table after its heading: a screen beside may have a part of the same name. */
  table: (heading: string) => string;
}
type Emits = { go: [to: Place] };

/** French sets a space before these signs: a line must not start with one. */
const typeset = (text: string) => text.replace(/ ([:;?!»])/g, "\u00a0$1");

const DocumentationText: FunctionalComponent<Props, Emits> = (props, { emit }) => {
  const words = (content: Inline[]): (VNode | string)[] =>
    content.map((one) => {
      if (one.kind === "text") return typeset(one.text);
      if (one.kind === "code") return h("code", one.text);
      if (one.kind === "strong") return h("strong", words(one.content));
      const to = follow(props.page, one.to);
      if (!to) {
        // Another site: it opens in the browser, and its address is read before the click.
        const url = webLink(one.to);
        if (!url) return h("span", words(one.content));
        return h("a", { class: "inline", href: url, title: url, target: "_blank", rel: "noreferrer" }, [
          ...words(one.content),
          h("span", { "aria-hidden": "true" }, "\u00a0↗"),
          " ",
          h("span", { class: "visually-hidden" }, addressText.opens),
        ]);
      }
      const onClick = (event: MouseEvent) => {
        event.preventDefault();
        emit("go", to);
      };
      return h("a", { class: "inline", href: props.address(to), onClick }, words(one.content));
    });
  let above = "";
  return props.blocks.map((block) => {
    switch (block.kind) {
      case "heading":
        above = plain(block.content);
        return h(
          `h${Math.min(6, props.under + block.level - 1)}`,
          { id: `${props.prefix}-${block.id}`, tabindex: -1 },
          words(block.content),
        );
      case "paragraph":
        return h("p", words(block.content));
      case "code":
        return h("pre", { class: "log mono" }, block.text);
      case "list":
        return h(block.start === null ? "ul" : "ol", block.start === null ? {} : { start: block.start }, block.items.map((item) => h("li", words(item))));
      case "table":
        return h(
          "div",
          { class: "scroll", role: "region", tabindex: 0, "aria-label": props.table(above) },
          h("table", [
            h("thead", h("tr", block.head.map((cell) => h("th", { scope: "col" }, words(cell))))),
            h("tbody", block.rows.map((row) => h("tr", row.map((cell) => h("td", words(cell)))))),
          ]),
        );
    }
  });
};
DocumentationText.props = ["blocks", "page", "prefix", "under", "address", "table"];
DocumentationText.emits = ["go"];
export default DocumentationText;
