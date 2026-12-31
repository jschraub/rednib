use super::{Failure, Github, repository};
use rednib_core::discussion::*;
use serde_json::{Value, json};
const FIELDS: &str = "id body url createdAt updatedAt author{login} authorAssociation viewerDidAuthor viewerCanUpdate viewerCanDelete";
const INLINE: &str = "state diffHunk originalCommit{oid} pullRequestReview{id}";
fn text(v: &Value) -> Result<String, Failure> {
    v.as_str().map(String::from).ok_or(Failure::Invalid)
}
fn parse<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, Failure> {
    serde_json::from_value(v).map_err(|_| Failure::Invalid)
}
impl Github {
    fn query(&self, query: &str, vars: Value) -> Result<Value, Failure> {
        let t = &self.transport;
        if t.cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Failure::Offline);
        }
        let r = t
            .client
            .post(format!("{}/graphql", t.base))
            .bearer_auth(&t.token)
            .json(&json!({"query":query,"variables":vars}))
            .send()
            .map_err(|_| Failure::Offline)?;
        match r.status().as_u16() {
            200 => (),
            401 => return Err(Failure::Rejected),
            429 => return Err(Failure::Limited),
            _ => return Err(Failure::Denied),
        }
        let mut v: Value = r.json().map_err(|_| Failure::Invalid)?;
        if !v["errors"].is_null() {
            return Err(Failure::Denied);
        }
        Ok(v["data"].take())
    }
    fn nodes(
        &self,
        id: &str,
        kind: &str,
        field: &str,
        fields: &str,
    ) -> Result<Vec<Value>, Failure> {
        let query = format!(
            "query($id:ID!,$cursor:String){{node(id:$id){{... on {kind}{{{field}(first:50,after:$cursor){{nodes{{{fields}}} pageInfo{{hasNextPage endCursor}}}}}}}}}}"
        );
        let mut rows = vec![];
        let mut cursor = None;
        for _ in 0..1000 {
            let data = self.query(&query, json!({"id":id,"cursor":cursor}))?;
            let page = &data["node"][field];
            rows.extend(
                page["nodes"]
                    .as_array()
                    .ok_or(Failure::Invalid)?
                    .iter()
                    .cloned(),
            );
            if !page["pageInfo"]["hasNextPage"]
                .as_bool()
                .ok_or(Failure::Invalid)?
            {
                return Ok(rows);
            }
            let next = text(&page["pageInfo"]["endCursor"])?;
            if cursor.as_ref() == Some(&next) {
                return Err(Failure::Invalid);
            }
            cursor = Some(next);
        }
        Err(Failure::Invalid)
    }
    pub fn discussion(
        &self,
        repo: &str,
        number: u64,
        proposal: u64,
    ) -> Result<Discussion, Failure> {
        if !repository(repo) {
            return Err(Failure::Invalid);
        }
        let (owner, name) = repo.split_once('/').unwrap();
        let data=self.query("query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){viewerPermission isArchived pullRequest(number:$number){id fullDatabaseId headRefOid baseRefOid baseRefName state locked author{login}}}}",json!({"owner":owner,"name":name,"number":number}))?;
        let r = &data["repository"];
        let p = &r["pullRequest"];
        if p["fullDatabaseId"]
            .as_u64()
            .or_else(|| p["fullDatabaseId"].as_str()?.parse().ok())
            != Some(proposal)
        {
            return Err(Failure::Mismatch);
        }
        let node = text(&p["id"])?;
        let mut result = Discussion {
            reviewer: self.account.id,
            login: self.account.login.clone(),
            proposal,
            node: node.clone(),
            head: text(&p["headRefOid"])?,
            base: text(&p["baseRefOid"])?,
            target: text(&p["baseRefName"])?,
            author: text(&p["author"]["login"])?,
            permission: r["viewerPermission"].as_str().unwrap_or_default().into(),
            open: p["state"] == "OPEN" && r["isArchived"] == false,
            locked: p["locked"] != false,
            ..Default::default()
        };
        let messages = |field, extra: &str| -> Result<Vec<Message>, Failure> {
            self.nodes(&node, "PullRequest", field, &format!("{FIELDS} {extra}"))?
                .into_iter()
                .map(parse)
                .collect()
        };
        result.general = messages("comments", "")?;
        result.reviews = messages("reviews", "state commit{oid}")?;
        let fields = format!("{FIELDS} {INLINE}");
        for raw in self.nodes(&node,"PullRequest","reviewThreads",&format!("id path diffSide line startLine originalLine originalStartLine isOutdated isResolved viewerCanReply viewerCanResolve viewerCanUnresolve comments(first:20){{nodes{{{fields}}} pageInfo{{hasNextPage}}}}"))?{
 let mut t:Thread=parse(raw.clone())?;
 t.messages=if raw["comments"]["pageInfo"]["hasNextPage"]==false{parse(raw["comments"]["nodes"].clone())?}else{self.nodes(&t.id,"PullRequestReviewThread","comments",&fields)?.into_iter().map(parse).collect::<Result<_,_>>()?};
 t.messages.sort_by(|a,b|a.created_at.cmp(&b.created_at));result.threads.push(t);
 }
        for review in &result.reviews {
            if review.viewer_did_author && review.state.as_deref() == Some("PENDING") {
                result.pending.push(review.clone());
                let comments = self.nodes(&review.id, "PullRequestReview", "comments", &fields)?;
                for raw in comments {
                    result.pending.push(parse(raw)?)
                }
            }
        }
        Ok(result)
    }
}
