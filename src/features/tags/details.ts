import { api } from "../../shared/ipc";
import { TagDetailsCache } from "./detailsCache";
export const tagDetails = new TagDetailsCache(api.tagDetails);
