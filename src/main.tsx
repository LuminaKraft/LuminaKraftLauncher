import ReactDOM from "react-dom/client";
import App from "./App";
import "./i18n";
import { initBootIntro } from "./intro/bootIntro";

initBootIntro();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <App />,
);
