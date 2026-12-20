//! Prints which agents this computer has and their models. Uses nothing of their allowance.

use std::time::Instant;

use emotion_agent::{Agent, Tools};

fn main() {
    let start = Instant::now();
    let tools = Tools::find();
    println!("looked in {:.1?}", start.elapsed());
    for agent in Agent::ALL {
        let start = Instant::now();
        let found = tools.check(agent);
        println!("{} ({:.1?})", agent.name(), start.elapsed());
        match found {
            Err(missing) => println!("  {missing:?}"),
            Ok(ready) => {
                for model in ready.models {
                    let id = model.id.as_deref().unwrap_or("(its own choice)");
                    println!("  {id}: {} {:?}", model.name, model.efforts);
                }
            }
        }
    }
}
