// LidPush — Smart GitHub Sync
// Copyright (C) 2026 Lidprex Labs
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

mod auth_status;
mod authenticate_pat;
mod build_user;
mod error_page;
mod exchange_callback_code;
mod http;
mod logout;
mod oauth_callback;
mod oauth_url;
mod opening_page;
mod types;

pub use auth_status::auth_status;
pub use authenticate_pat::authenticate_pat;
pub use logout::logout;
pub use oauth_callback::oauth_callback;
pub use oauth_url::get_oauth_url;
